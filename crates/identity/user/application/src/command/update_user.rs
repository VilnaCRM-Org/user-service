//! Updates the profile of an account (`UpdateUserCommandHandler`), for `PATCH` and `PUT` on
//! `/api/users/{id}` and for the mutation `updateUser`.
//!
//! The command carries the values the adapter has validated and resolved: the address and the
//! initials to apply (the current ones when the client sent none), and the new password when there
//! is one. The handler decides which proof the caller owes:
//!
//! - initials: the signed-in owner is enough;
//! - a password change: the current password, and only for an account whose owner knows its
//!   password (the first password goes through story 8.3);
//! - an e-mail change: a recent sign-in plus the second factor when it is on. The change itself is
//!   only requested: the address becomes the pending one and `EmailChangeRequested` is queued;
//! - a current password that is sent is always verified.
//!
//! The account, the revocation of the other sessions (reason `password_change`) and the events go
//! to the store in one transaction; the read cache of the account is forgotten with it.

use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Command,
    CommandHandler, DomainEvent, Uuid, UuidGenerator,
};
use user_domain::access_token::Principal;
use user_domain::credential::{HashingFailed, PasswordHasher};
use user_domain::profile::{
    EventsFailed, OtherSessions, ProfileChange, ProfileError, ProfileStore,
};
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::user::{
    AllSessionsRevoked, EventContext, Initials, User, UserRepository, UserRepositoryError,
    UserUpdated,
};

use crate::query::get_user::access::{owns, user_role};
use crate::step_up::{StepUp, StepUpError};

/// Updates the user `id` for `caller`.
#[derive(Clone, PartialEq, Eq)]
pub struct UpdateUser {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks.
    pub caller: Principal,
    /// The address to apply: the current one when the client sent none.
    pub email: String,
    /// The initials to apply; `None` keeps the current ones.
    pub initials: Option<Initials>,
    /// The new password, when there is one.
    pub new_password: Option<String>,
    /// The current password, when the client sent it.
    pub old_password: Option<String>,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
}

impl std::fmt::Debug for UpdateUser {
    /// Prints who is updated and leaves every secret out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UpdateUser")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl UpdateUser {
    /// Whether the update changes the password: a new password that is not the current one
    /// (`UserUpdate::changesPassword`).
    #[must_use]
    pub fn changes_password(&self) -> bool {
        self.new_password
            .as_deref()
            .is_some_and(|new| Some(new) != self.old_password.as_deref())
    }
}

impl Command for UpdateUser {
    type Error = UpdateUserError;
    const NAME: &'static str = "UpdateUser";
}

/// An update was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum UpdateUserError {
    /// No user has the identifier.
    #[error("user not found")]
    NotFound,
    /// The caller may not update this record: it lacks the role or is not the owner.
    #[error("access denied")]
    Forbidden,
    /// The current password is missing, wrong, or the account has no known password.
    #[error("Old password is invalid")]
    InvalidPassword,
    /// The step-up check of an e-mail change refused it.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The password could not be hashed or checked.
    #[error("the password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// The update could not be stored.
    #[error("the update could not be stored")]
    Store(#[source] ProfileError),
}

impl UpdateUserError {
    /// The stable code of [`UpdateUserError::InvalidPassword`].
    pub const INVALID_PASSWORD_CODE: &'static str = "INVALID_PASSWORD";
    /// The translation template of [`UpdateUserError::InvalidPassword`].
    pub const INVALID_PASSWORD_TEMPLATE: &'static str = "error.invalid-password";
}

/// What the handler reads and writes.
#[derive(Debug, Clone)]
pub struct UpdateUserPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Hashes and verifies passwords.
    pub hasher: Arc<dyn PasswordHasher>,
    /// The step-up checks of an e-mail change.
    pub step_up: StepUp,
    /// Stores the update, the revocation and the events in one transaction.
    pub store: Arc<dyn ProfileStore>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifier of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Handles [`UpdateUser`].
#[derive(Debug, Clone)]
pub struct UpdateUserHandler {
    ports: UpdateUserPorts,
}

/// What the events of one update are built from.
struct Raised {
    recorded: Vec<Box<dyn DomainEvent>>,
    revocation: Revocation,
}

/// The event that tells how many sessions the update revoked, but for the count.
#[derive(Debug, Clone, Copy)]
struct Revocation {
    context: EventContext,
    user_id: Uuid,
}

impl UpdateUserHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: UpdateUserPorts) -> Self {
        Self { ports }
    }

    async fn update(&self, command: UpdateUser) -> Result<(), UpdateUserError> {
        user_role(Some(&command.caller)).ok_or(UpdateUserError::Forbidden)?;
        let mut user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await
            .map_err(UpdateUserError::Users)?
            .ok_or(UpdateUserError::NotFound)?;
        if !owns(Some(&command.caller), &user) {
            return Err(UpdateUserError::Forbidden);
        }
        self.authorize(&command, &user).await?;
        let hash = self.hash_new_password(&command).await?;
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        let raised = raise(&mut user, &command, hash, context);
        let revokes = command.changes_password();
        let topic = self.ports.events_topic.as_str();
        let events = |revoked: RevokedCount| {
            update_messages(&raised, topic, revokes.then_some(revoked)).map_err(unwritable)
        };
        let change = ProfileChange {
            user: &user,
            revoke_others: revokes.then(|| OtherSessions {
                keep_session_id: command.caller.session_id(),
                at: now,
            }),
        };
        self.ports
            .store
            .store(&change, &events)
            .await
            .map_err(UpdateUserError::Store)?;
        if revokes {
            self.ports.audit.record(
                &AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user.id()))
                    .with_reason(RevocationReason::PasswordChange.as_str()),
            );
        }
        Ok(())
    }

    /// The proof the update owes: the current password when it is sent or the password changes, and
    /// the step-up when the address changes.
    async fn authorize(&self, command: &UpdateUser, user: &User) -> Result<(), UpdateUserError> {
        if (command.changes_password() || command.old_password.is_some())
            && !self
                .is_current_password(user, command.old_password.as_deref())
                .await?
        {
            return Err(UpdateUserError::InvalidPassword);
        }
        if user.is_email_change(&command.email) {
            self.ports
                .step_up
                .assert_step_up(&command.caller, user, command.two_factor_code.as_deref())
                .await?;
        }
        Ok(())
    }

    async fn is_current_password(
        &self,
        user: &User,
        old_password: Option<&str>,
    ) -> Result<bool, UpdateUserError> {
        let Some(old_password) = old_password else {
            return Ok(false);
        };
        if !user.has_password() {
            return Ok(false);
        }
        self.ports
            .hasher
            .verify(user.password_hash(), old_password)
            .await
            .map_err(UpdateUserError::Hashing)
    }

    async fn hash_new_password(
        &self,
        command: &UpdateUser,
    ) -> Result<Option<String>, UpdateUserError> {
        match command
            .new_password
            .as_deref()
            .filter(|_| command.changes_password())
        {
            Some(plain) => self
                .ports
                .hasher
                .hash(plain)
                .await
                .map(Some)
                .map_err(UpdateUserError::Hashing),
            None => Ok(None),
        }
    }
}

/// Applies the update to `user` and takes the events it recorded.
fn raise(
    user: &mut User,
    command: &UpdateUser,
    hash: Option<String>,
    context: EventContext,
) -> Raised {
    let previous_initials = user.initials().to_owned();
    user.update(&command.email, command.initials.as_ref(), hash, context);
    user.record_user_updated(None, previous_initials != user.initials(), context);
    Raised {
        recorded: user.pull_domain_events(),
        revocation: Revocation {
            context,
            user_id: user.id(),
        },
    }
}

/// The envelopes of the update: the events that the user recorded, with the id of the user and the
/// event name and never the address, then the revocation of the other sessions when the password
/// changed.
fn update_messages(
    raised: &Raised,
    topic: &str,
    revoked: Option<RevokedCount>,
) -> Result<Vec<OutboxMessage>, EnvelopeError> {
    let mut messages = Vec::new();
    for event in &raised.recorded {
        let id = event.aggregate_id().to_string();
        let data = if event.event_type() == UserUpdated::EVENT_TYPE {
            json!({ "userId": id, "fullNameChanged": full_name_changed(event.as_ref()) })
        } else {
            json!({ "userId": id })
        };
        messages.push(user_event_message(topic, event.as_ref(), &data)?);
    }
    if let Some(revoked) = revoked {
        let event = AllSessionsRevoked {
            event_id: raised.revocation.context.event_id,
            occurred_at: raised.revocation.context.occurred_at,
            user_id: raised.revocation.user_id,
            reason: RevocationReason::PasswordChange.as_str().to_owned(),
            revoked_count: revoked.sessions,
        };
        let data = json!({
            "userId": event.user_id.to_string(),
            "reason": event.reason,
            "revokedCount": event.revoked_count,
        });
        messages.push(user_event_message(topic, &event, &data)?);
    }
    Ok(messages)
}

/// Whether the recorded `UserUpdated` says that the name changed.
fn full_name_changed(event: &dyn DomainEvent) -> bool {
    let any: &dyn std::any::Any = event;
    any.downcast_ref::<UserUpdated>()
        .is_some_and(|updated| updated.full_name_changed)
}

/// The failure that the port of the store knows: the cause is dropped, as the event is only ever
/// refused for its time.
const fn unwritable(_error: EnvelopeError) -> EventsFailed {
    EventsFailed
}

#[async_trait::async_trait]
impl CommandHandler<UpdateUser> for UpdateUserHandler {
    async fn handle(&self, command: UpdateUser) -> Result<(), UpdateUserError> {
        self.update(command).await
    }
}

#[cfg(test)]
mod tests;
