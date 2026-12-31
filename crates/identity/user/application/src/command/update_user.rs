//! Updates the profile of an account (`UpdateUserCommandHandler`), for `PATCH` and `PUT` on
//! `/api/users/{id}` and for the mutation `updateUser`.
//!
//! The command carries the values the adapter has validated and resolved: the address and the
//! initials to apply (the current ones when the client sent none), and the new password when there
//! is one. The handler decides which proof the caller owes:
//!
//! - initials: the signed-in owner is enough;
//! - a password change: a recent sign-in, the second factor when it is on, and the current
//!   password, and only for an account whose owner knows its password (the first password goes
//!   through story 8.3);
//! - an e-mail change: a recent sign-in, the current password when the account has one and no
//!   second factor, and the second factor when it is on. The change itself is only requested:
//!   the address becomes the pending one and `EmailChangeRequested` is queued;
//! - a current password that is sent is always verified, and a wrong one counts as a failed attempt
//!   in the lockout of the sign-in (same store, threshold and window): while the account is locked
//!   for the client network the update is refused with 423 before the password is looked at, the
//!   failure that reaches the limit writes the audit line of the lockout, and a correct password
//!   forgets the failures of the network, as a successful sign-in does.
//!
//! An address change issues the confirmation token (mailed to the new address) and the cancellation
//! token (mailed to the old one) with the request that holds their digests; resubmitting the
//! current address withdraws the pending change and its request.
//!
//! The account, the request of an address change, the revocation of the other sessions (reason
//! `password_change`) and the events go to the store in one transaction; the read cache of the
//! account is forgotten with it.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Command,
    CommandHandler, Counter, DomainEvent, Locale, Metrics, Uuid, UuidGenerator,
};
use user_domain::access_token::Principal;
use user_domain::confirmation::SignupMailLimitReached;
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator, TokenHash};
use user_domain::email_change::{
    EmailChangeIssue, EmailChangeRequest, EmailChangeWrite, RequestedChange, TOKEN_BYTES,
};
use user_domain::lockout::{LockoutStore, LockoutStoreError};
use user_domain::profile::{
    EmailChangeLimiter, EmailChangeRefusal, EventsFailed, OtherSessions, ProfileChange,
    ProfileError, ProfileStore,
};
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::user::{
    AllSessionsRevoked, EventContext, Initials, User, UserRepository, UserRepositoryError,
    UserUpdated, normalize_email,
};

use crate::audit;
use crate::command::email_change::{Addresses, Tokens, request_intents};
use crate::query::get_user::access::{owns, user_role};
use crate::step_up::{StepUp, StepUpError};

/// Updates the user `id` for `caller`.
#[derive(Clone, PartialEq, Eq)]
pub struct UpdateUser {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks.
    pub caller: Principal,
    /// The language of the request, which the mails of an address change and their links are in.
    pub locale: Locale,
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
    /// The address of the client as the service read it, which the lockout reduces to its network.
    pub client_address: String,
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
    /// The current password is missing, wrong, or the account has no known password (for an
    /// address change: missing or wrong for an account with a password and no second factor).
    #[error("Old password is invalid")]
    InvalidPassword,
    /// The account is locked by wrong current passwords: the same lock as of the sign-in.
    #[error("the account is temporarily locked; retry after {retry_after:?}")]
    Locked {
        /// How long the client should wait (the `Retry-After` of the sign-in).
        retry_after: Duration,
    },
    /// The lockout store or the limits of the address changes cannot answer, so nothing is decided.
    #[error("the counters are unavailable; retry after {retry_after:?}")]
    Unavailable {
        /// How long the client should wait before it tries again.
        retry_after: Duration,
    },
    /// The step-up check of an e-mail or password change refused it.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The password could not be hashed or checked.
    #[error("the password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// The confirmation mails of the day are used up, so the address was not changed.
    #[error(transparent)]
    MailLimit(#[from] SignupMailLimitReached),
    /// The update could not be stored.
    #[error("the update could not be stored")]
    Store(#[source] ProfileError),
}

impl UpdateUserError {
    /// The stable code of [`UpdateUserError::InvalidPassword`].
    pub const INVALID_PASSWORD_CODE: &'static str = "INVALID_PASSWORD";
    /// The translation template of [`UpdateUserError::InvalidPassword`].
    pub const INVALID_PASSWORD_TEMPLATE: &'static str = "error.invalid-password";

    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::InvalidPassword => Some("invalid_password"),
            Self::StepUp(error) => error.refusal(),
            Self::NotFound
            | Self::Locked { .. }
            | Self::Unavailable { .. }
            | Self::Hashing(..)
            | Self::Users(..)
            | Self::MailLimit(..)
            | Self::Store(..) => None,
        }
    }
}

/// What the handler reads and writes.
#[derive(Debug, Clone)]
pub struct UpdateUserPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Hashes and verifies passwords.
    pub hasher: Arc<dyn PasswordHasher>,
    /// The step-up checks of an e-mail or password change.
    pub step_up: StepUp,
    /// Limits the address changes of an account and of a client.
    pub email_changes: Arc<dyn EmailChangeLimiter>,
    /// Stores the update, the revocation and the events in one transaction.
    pub store: Arc<dyn ProfileStore>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifier of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The counters of failed passwords, shared with the sign-in.
    pub lockout: Arc<dyn LockoutStore>,
    /// The counters of the service.
    pub metrics: Arc<dyn Metrics>,
    /// The topic of the events of the users.
    pub events_topic: String,
    /// Generates the tokens of an e-mail change.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Digests the tokens of an e-mail change.
    pub token_hash: Arc<dyn TokenHash>,
    /// The origin the links of the mails are built on.
    pub frontend_base_url: String,
}

/// Handles [`UpdateUser`].
#[derive(Debug, Clone)]
pub struct UpdateUserHandler {
    ports: UpdateUserPorts,
}

/// What the events of one update are built from.
pub(crate) struct Raised {
    pub(crate) recorded: Vec<Box<dyn DomainEvent>>,
    pub(crate) revocation: Revocation,
}

/// The event that tells how many sessions the update revoked, but for the count.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Revocation {
    pub(crate) context: EventContext,
    pub(crate) user_id: Uuid,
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
        self.ports.step_up.assert_signed_in(&command.caller).await?;
        self.authorize(&command, &user).await?;
        let hash = self.hash_new_password(&command).await?;
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        let changes_email = user.is_email_change(&command.email);
        let issue = changes_email.then(|| self.issue(&user, &command, context));
        let revokes = command.changes_password();
        // Every update writes the pending address, so every update rests on the copy read above.
        let checked = User::restore(user.record().clone());
        let raised = raise(&mut user, &command, hash, context);
        let topic = self.ports.events_topic.as_str();
        let events = |revoked: RevokedCount| {
            update_messages(&raised, topic, revokes.then_some(revoked)).map_err(unwritable)
        };
        let change = ProfileChange {
            user: &user,
            checked: Some(&checked),
            revoke_others: revokes.then(|| OtherSessions {
                keep_session_id: command.caller.session_id(),
                at: now,
            }),
            email_change: issue
                .as_ref()
                .map_or(EmailChangeWrite::Withdraw, EmailChangeWrite::Replace),
        };
        self.ports
            .store
            .store(&change, &events)
            .await
            .map_err(not_stored)?;
        if revokes {
            self.audit_revocation(&user);
        }
        Ok(())
    }

    fn audit_revocation(&self, user: &User) {
        self.ports.audit.record(
            &AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user.id()))
                .with_reason(RevocationReason::PasswordChange.as_str()),
        );
    }

    /// The request of the change of `user` to the address of `command` and the two mails that carry
    /// its tokens, in the language of `command`.
    fn issue(&self, user: &User, command: &UpdateUser, context: EventContext) -> EmailChangeIssue {
        let new_email = command.email.as_str();
        let confirmation = self.ports.tokens.generate(TOKEN_BYTES);
        let cancellation = self.ports.tokens.generate(TOKEN_BYTES);
        let confirmation_hash = self.ports.token_hash.digest(&confirmation);
        let cancellation_hash = self.ports.token_hash.digest(&cancellation);
        let mails = request_intents(
            context.event_id,
            &self.ports.frontend_base_url,
            Addresses {
                old: user.email(),
                new: new_email,
            },
            &Tokens {
                confirmation: &confirmation,
                confirmation_hash: &confirmation_hash,
                cancellation: &cancellation,
                cancellation_hash: &cancellation_hash,
            },
            command.locale,
        );
        EmailChangeIssue {
            request: EmailChangeRequest::issue(
                RequestedChange {
                    confirmation_token_hash: confirmation_hash,
                    cancellation_token_hash: cancellation_hash,
                    user_id: user.id(),
                    old_email: user.email().to_owned(),
                    new_email: new_email.to_owned(),
                },
                context.occurred_at,
            ),
            mails,
        }
    }

    /// The proof the update owes, in the order of the other sensitive changes: for an address or a
    /// password change a recent sign-in, then the current password when it is sent, when the
    /// password changes or when the address of an account with a password and no second factor
    /// changes, and last the second factor of an address or password change, so a refusal before
    /// it spends no code.
    async fn authorize(&self, command: &UpdateUser, user: &User) -> Result<(), UpdateUserError> {
        let sensitive = user.is_email_change(&command.email) || command.changes_password();
        if sensitive {
            self.ports
                .step_up
                .assert_recent_sign_in(&command.caller)
                .await?;
        }
        if (command.changes_password()
            || command.old_password.is_some()
            || owes_password_for_address(command, user))
            && !self.is_current_password(command, user).await?
        {
            return Err(UpdateUserError::InvalidPassword);
        }
        self.admit_address_change(command, user).await?;
        if sensitive {
            self.ports
                .step_up
                .assert_second_factor(user, command.two_factor_code.as_deref())
                .await?;
        }
        Ok(())
    }

    /// Takes an address change from the limits of the account and of the client. It comes after the
    /// password and after the check that a code was sent, so that a request that lacks its proof
    /// uses nothing up, and before the code is checked, so that a refusal spends no code. A wrong
    /// code does use up a change.
    async fn admit_address_change(
        &self,
        command: &UpdateUser,
        user: &User,
    ) -> Result<(), UpdateUserError> {
        if !user.is_email_change(&command.email) {
            return Ok(());
        }
        StepUp::assert_code_sent(user, command.two_factor_code.as_deref())?;
        self.ports
            .email_changes
            .admit(&user.id().to_string(), &command.client_address)
            .await
            .map_err(|refusal| match refusal {
                EmailChangeRefusal::Reached(reached) => UpdateUserError::MailLimit(reached),
                EmailChangeRefusal::Unavailable { retry_after } => {
                    UpdateUserError::Unavailable { retry_after }
                }
            })
    }

    /// Whether the current password is the password of the account, under the lockout of the
    /// sign-in: a locked account is refused before the password is looked at, and again after the
    /// verification when a parallel request locked it meanwhile; a wrong password is counted; a
    /// correct one forgets the failures of the client network. A missing password is no guess and
    /// is not counted.
    async fn is_current_password(
        &self,
        command: &UpdateUser,
        user: &User,
    ) -> Result<bool, UpdateUserError> {
        let email = normalize_email(user.email());
        let network = command.client_address.as_str();
        let lockout = &self.ports.lockout;
        if lockout
            .is_locked(&email, network)
            .await
            .map_err(unavailable)?
        {
            return Err(self.locked(user, network));
        }
        let Some(old_password) = command.old_password.as_deref() else {
            return Ok(false);
        };
        let correct = user.has_password()
            && self
                .ports
                .hasher
                .verify(user.password_hash(), old_password)
                .await
                .map_err(UpdateUserError::Hashing)?;
        if lockout
            .is_locked(&email, network)
            .await
            .map_err(unavailable)?
        {
            return Err(self.locked(user, network));
        }
        if correct {
            lockout.clear(&email, network).await.map_err(unavailable)?;
            return Ok(true);
        }
        if lockout
            .record_failure(&email, network)
            .await
            .map_err(unavailable)?
        {
            self.ports.metrics.increment(Counter::AccountLockouts, &[]);
            return Err(self.locked(user, network));
        }
        Ok(false)
    }

    /// The refusal of a locked account, with the audit line of the sign-in's lockout.
    fn locked(&self, user: &User, network: &str) -> UpdateUserError {
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::Lockout, AuditSubject::User(user.id())),
            network,
        ));
        UpdateUserError::Locked {
            retry_after: self.ports.lockout.policy().lock_duration,
        }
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

/// A change of the account that overtook the update asks for a new sign-in, which a password
/// reset, having revoked the sessions, asks for anyway.
const fn not_stored(error: ProfileError) -> UpdateUserError {
    match error {
        ProfileError::CredentialsChanged => {
            UpdateUserError::StepUp(StepUpError::ReauthenticationRequired)
        }
        ProfileError::MailLimit(reached) => UpdateUserError::MailLimit(reached),
        other @ (ProfileError::Events(_) | ProfileError::Unavailable) => {
            UpdateUserError::Store(other)
        }
    }
}

/// The refusal that the unreachable lockout store earns: the sign-in fails closed in the same way.
const fn unavailable(error: LockoutStoreError) -> UpdateUserError {
    UpdateUserError::Unavailable {
        retry_after: error.retry_after,
    }
}

/// Whether the change of the address owes the current password: the account has a password and no
/// second factor, which is the proof of the other accounts. An account without a password has only
/// the recent sign-in to give.
fn owes_password_for_address(command: &UpdateUser, user: &User) -> bool {
    user.is_email_change(&command.email) && user.has_password() && !user.is_two_factor_enabled()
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
pub(crate) fn update_messages(
    raised: &Raised,
    topic: &str,
    revoked: Option<RevokedCount>,
) -> Result<Vec<OutboxMessage>, EnvelopeError> {
    let mut messages = Vec::new();
    for event in &raised.recorded {
        messages.push(user_event_message(
            topic,
            event.as_ref(),
            &event_data(event.as_ref()),
        )?);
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

/// The data of the envelope of a recorded event: the id of the user and the event name, never the
/// address; a `UserUpdated` also says whether the name changed.
pub(crate) fn event_data(event: &dyn DomainEvent) -> serde_json::Value {
    let id = event.aggregate_id().to_string();
    if event.event_type() == UserUpdated::EVENT_TYPE {
        json!({ "userId": id, "fullNameChanged": full_name_changed(event) })
    } else {
        json!({ "userId": id })
    }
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
        let caller = (
            Some(command.caller.subject().to_owned()),
            command.caller.session_id().map(str::to_owned),
        );
        self.update(command).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.0.as_deref(),
                caller.1.as_deref(),
                error.refusal(),
            );
        })
    }
}

#[cfg(test)]
mod tests;
