//! Confirms a password reset (`ConfirmPasswordResetCommandHandler` and
//! `PasswordResetConfirmationService` of the PHP service, and the notice mail of
//! `PasswordResetConfirmedEventSubscriber`).
//!
//! The token is looked up by its digest and checked in the order of the PHP validators (it exists,
//! it is not expired, it is not used); then the owner is read and the new password hashed. One
//! transaction then consumes the token with a conditional update, so of several parallel
//! confirmations exactly one wins, replaces the password, runs the registered credential-reset
//! hooks (the passkeys), revokes every session and refresh token of the user with the reason
//! `password_reset` and writes the outbox rows of the events and the intent of the notice mail. The
//! failed sign-ins of the account are forgotten and the caches of the user are dropped after the
//! commit.

pub mod error;

use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::user_event_message;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, BoxError, Clock, Command,
    CommandHandler, DomainEvent, Locale, UuidGenerator,
};
use user_domain::credential::{PasswordHasher, TokenHash};
use user_domain::lockout::{LockoutStore, LockoutStoreError};
use user_domain::password_reset::confirmation::{REVOCATION_REASON, RevocationMessage};
use user_domain::password_reset::{
    PasswordResetConfirmation, PasswordResetConfirmed, PasswordResetConfirmer, check,
};
use user_domain::session::AllSessionsRevoked;
use user_domain::user::{EventContext, UserRepository, normalize_email};

use crate::audit;
use crate::credential_reset::CredentialResetHooks;
pub use error::ConfirmPasswordResetError;

/// The subscriber of the delivery key: the notice mail of `user.password_reset_confirmed`.
pub const SUBSCRIBER: &str = "password_reset_confirmed_email";

/// The role of the delivery key: the mail to the owner of the account.
pub const ROLE: &str = "recipient";

/// The catalogue key of the subject of the notice.
pub const SUBJECT_KEY: &str = "email.password.reset.confirmed.subject";

/// The catalogue key of the text of the notice.
pub const TEXT_KEY: &str = "email.password.reset.confirmed.text";

/// Confirms the reset that `token` stands for and sets `new_password`.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmPasswordReset {
    /// The token as the client sent it; it is never logged.
    pub token: String,
    /// The new password; it is never logged.
    pub new_password: String,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for ConfirmPasswordReset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmPasswordReset")
            .finish_non_exhaustive()
    }
}

impl Command for ConfirmPasswordReset {
    type Error = ConfirmPasswordResetError;
    const NAME: &'static str = "ConfirmPasswordReset";
}

/// What the handler needs from the outside.
#[derive(Debug, Clone)]
pub struct ConfirmPasswordResetPorts {
    /// The users, to read the owner of the token.
    pub users: Arc<dyn UserRepository>,
    /// Reads the token and applies the confirmation in one transaction.
    pub confirmer: Arc<dyn PasswordResetConfirmer>,
    /// The hooks that drop the credentials of the user in that transaction.
    pub hooks: CredentialResetHooks,
    /// Hashes the new password.
    pub hasher: Arc<dyn PasswordHasher>,
    /// Digests the token.
    pub token_hash: Arc<dyn TokenHash>,
    /// Forgets the failed sign-ins of the account.
    pub lockout: Arc<dyn LockoutStore>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Handles [`ConfirmPasswordReset`].
#[derive(Debug, Clone)]
pub struct ConfirmPasswordResetHandler {
    ports: ConfirmPasswordResetPorts,
}

impl ConfirmPasswordResetHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: ConfirmPasswordResetPorts) -> Self {
        Self { ports }
    }

    async fn confirm(
        &self,
        command: ConfirmPasswordReset,
    ) -> Result<(), ConfirmPasswordResetError> {
        let now = self.ports.clock.now();
        let digest = self.ports.token_hash.digest(&command.token);
        let found = self.ports.confirmer.find(&digest).await?;
        let token = check(found, now)?;
        let mut user = self
            .ports
            .users
            .find_by_id(&token.user_id.to_string())
            .await?
            .ok_or(ConfirmPasswordResetError::UserNotFound)?;
        let hash = self.ports.hasher.hash(&command.new_password).await?;
        user.set_password_hash(hash);
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        user.record_user_updated(None, false, context);
        let confirmation = PasswordResetConfirmation {
            token_hash: digest,
            now,
            revocation: self.revocation(user.id(), now),
            outbox: self.outbox(&mut user, context)?,
            mails: vec![notice(&context, user.email())],
            user,
        };
        self.ports
            .confirmer
            .confirm(&confirmation, self.ports.hooks.all())
            .await?;
        self.after_commit(&confirmation, &command.client_address)
            .await;
        Ok(())
    }

    /// Builds the message of the revocation of every session once the transaction knows how many
    /// sessions it revoked; the event has an identifier of its own.
    fn revocation(
        &self,
        user_id: shared_domain::Uuid,
        occurred_at: std::time::SystemTime,
    ) -> RevocationMessage {
        let event_id = self.ports.ids.generate();
        let topic = self.ports.events_topic.clone();
        Arc::new(move |revoked_count| -> Result<OutboxMessage, BoxError> {
            let event = AllSessionsRevoked {
                event_id,
                occurred_at,
                user_id,
                reason: REVOCATION_REASON.as_str().to_owned(),
                revoked_count,
            };
            let data = json!({
                "userId": user_id.to_string(),
                "reason": event.reason,
                "revokedCount": revoked_count,
            });
            Ok(user_event_message(&topic, &event, &data)?)
        })
    }

    /// The envelopes of the events that follow the revocation: the confirmation, then the update
    /// of the user, both with the id of the user only.
    fn outbox(
        &self,
        user: &mut user_domain::user::User,
        context: EventContext,
    ) -> Result<Vec<OutboxMessage>, ConfirmPasswordResetError> {
        let confirmed = PasswordResetConfirmed {
            event_id: context.event_id,
            occurred_at: context.occurred_at,
            user_id: user.id(),
        };
        let mut events: Vec<Box<dyn DomainEvent>> = vec![Box::new(confirmed)];
        events.extend(user.pull_domain_events());
        events
            .iter()
            .map(|event| {
                let data = json!({ "userId": event.aggregate_id().to_string() });
                user_event_message(&self.ports.events_topic, event.as_ref(), &data)
                    .map_err(ConfirmPasswordResetError::Event)
            })
            .collect()
    }

    /// Forgets the failed sign-ins of the account and records the audit event. The password is
    /// changed and its sessions are gone by now, so a lockout store that fails is logged and does
    /// not turn the answer into an error.
    async fn after_commit(&self, confirmation: &PasswordResetConfirmation, client_address: &str) {
        let user = &confirmation.user;
        self.forget_failures(user.email()).await;
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(
                AuditKind::PasswordResetCompleted,
                AuditSubject::User(user.id()),
            ),
            client_address,
        ));
    }

    async fn forget_failures(&self, email: &str) {
        if let Err(error) = self
            .ports
            .lockout
            .clear_account(&normalize_email(email))
            .await
        {
            report_unlocked(&error);
        }
    }
}

/// Logs the lockout store that could not forget the failed sign-ins of a reset account.
fn report_unlocked(error: &LockoutStoreError) {
    tracing::warn!(%error, "the failed sign-ins of a reset account could not be cleared");
}

/// The intent of the notice mail to `recipient`, in English: the PHP mail was built by a worker
/// that has no request, so it always used the default locale. It carries no token.
fn notice(context: &EventContext, recipient: &str) -> MailIntent {
    MailIntent {
        key: DeliveryKey {
            event_id: context.event_id,
            event_type: PasswordResetConfirmed::EVENT_TYPE.to_owned(),
            subscriber: SUBSCRIBER.to_owned(),
            role: ROLE.to_owned(),
        },
        recipient: recipient.to_owned(),
        locale: Locale::En,
        template: MailTemplate::Notice,
        subject_key: SUBJECT_KEY.to_owned(),
        text_key: TEXT_KEY.to_owned(),
        variables: std::collections::BTreeMap::new(),
        token: None,
    }
}

#[async_trait::async_trait]
impl CommandHandler<ConfirmPasswordReset> for ConfirmPasswordResetHandler {
    async fn handle(&self, command: ConfirmPasswordReset) -> Result<(), ConfirmPasswordResetError> {
        self.confirm(command).await
    }
}

#[cfg(test)]
mod tests;
