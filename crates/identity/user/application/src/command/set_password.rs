//! Sets the first password of an account that has none (`SetPasswordCommandHandler`), for the
//! mutation `setPasswordUser`.
//!
//! An account that signed up with a social provider owns a random password that nobody knows
//! (`has_password` is false). Its owner may set a first password once, with the proof of a recent
//! sign-in and the second factor when it is on. An account that has a password answers 409, and the
//! check comes first so that a refused request does not spend the code of the owner.
//!
//! The account, the revocation of the other sessions (reason `password_change`) and the events go
//! to the store in one transaction; the read cache of the account is forgotten with it. A pending
//! e-mail change is withdrawn with it, as a password change through the profile update does.

use std::sync::Arc;

use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Command,
    CommandHandler, UuidGenerator,
};
use user_domain::access_token::Principal;
use user_domain::credential::{HashingFailed, PasswordHasher};
use user_domain::email_change::EmailChangeWrite;
use user_domain::profile::{
    EventsFailed, OtherSessions, ProfileChange, ProfileError, ProfileStore,
};
use user_domain::session::RevocationReason;
use user_domain::user::{
    EventContext, PasswordAlreadySet, User, UserRepository, UserRepositoryError,
};

use crate::audit;
use crate::command::update_user::{Raised, Revocation, update_messages};
use crate::query::get_user::access::{owns, user_role};
use crate::step_up::{StepUp, StepUpError};

/// Sets the first password of the user `id` for `caller`.
#[derive(Clone, PartialEq, Eq)]
pub struct SetPassword {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks.
    pub caller: Principal,
    /// The password to set.
    pub new_password: String,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for SetPassword {
    /// Prints who is updated and leaves every secret out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SetPassword")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Command for SetPassword {
    type Error = SetPasswordError;
    const NAME: &'static str = "SetPassword";
}

/// Setting the password was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum SetPasswordError {
    /// No user has the identifier.
    #[error("user not found")]
    NotFound,
    /// The caller may not change this record: it lacks the role or is not the owner.
    #[error("access denied")]
    Forbidden,
    /// The account has a password already.
    #[error(transparent)]
    AlreadySet(#[from] PasswordAlreadySet),
    /// The step-up check refused the change.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The password could not be hashed.
    #[error("the password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// The change could not be stored.
    #[error("the password could not be stored")]
    Store(#[source] ProfileError),
}

/// What the handler reads and writes.
#[derive(Debug, Clone)]
pub struct SetPasswordPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Hashes the password.
    pub hasher: Arc<dyn PasswordHasher>,
    /// The step-up checks.
    pub step_up: StepUp,
    /// Stores the account, the revocation and the events in one transaction.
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

/// Handles [`SetPassword`].
#[derive(Debug, Clone)]
pub struct SetPasswordHandler {
    ports: SetPasswordPorts,
}

impl SetPasswordHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: SetPasswordPorts) -> Self {
        Self { ports }
    }

    async fn set(&self, command: SetPassword) -> Result<(), SetPasswordError> {
        let mut user = self.authorized_user(&command).await?;
        let step_up = &self.ports.step_up;
        step_up.assert_recent_sign_in(&command.caller).await?;
        // Hashed before the second factor: a busy hasher then leaves the code of the owner unspent.
        let hash = self
            .ports
            .hasher
            .hash(&command.new_password)
            .await
            .map_err(SetPasswordError::Hashing)?;
        step_up
            .assert_second_factor(&user, command.two_factor_code.as_deref())
            .await?;
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        let checked = User::restore(user.record().clone());
        let raised = set_first_password(&mut user, hash, context)?;
        let topic = self.ports.events_topic.as_str();
        let change = ProfileChange {
            user: &user,
            checked: Some(&checked),
            revoke_others: Some(OtherSessions {
                keep_session_id: command.caller.session_id(),
                at: now,
            }),
            email_change: EmailChangeWrite::Withdraw,
        };
        self.ports
            .store
            .store(&change, &|revoked| {
                update_messages(&raised, topic, Some(revoked)).map_err(|_error| EventsFailed)
            })
            .await
            .map_err(not_stored)?;
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user.id()))
                .with_reason(RevocationReason::PasswordChange.as_str()),
            &command.client_address,
        ));
        Ok(())
    }

    /// The account of the caller when it has no password yet. The check comes before the step-up
    /// so that a refused request does not spend the code of the owner.
    async fn authorized_user(&self, command: &SetPassword) -> Result<User, SetPasswordError> {
        user_role(Some(&command.caller)).ok_or(SetPasswordError::Forbidden)?;
        let user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await
            .map_err(SetPasswordError::Users)?
            .ok_or(SetPasswordError::NotFound)?;
        if !owns(Some(&command.caller), &user) {
            return Err(SetPasswordError::Forbidden);
        }
        if user.has_password() {
            return Err(PasswordAlreadySet.into());
        }
        Ok(user)
    }
}

/// Gives `user` its first password, withdraws the pending e-mail change and answers the events.
fn set_first_password(
    user: &mut User,
    hash: String,
    context: EventContext,
) -> Result<Raised, PasswordAlreadySet> {
    user.set_initial_password(hash, context)?;
    user.cancel_email_change();
    user.record_user_updated(None, false, context);
    Ok(Raised {
        recorded: user.pull_domain_events(),
        revocation: Revocation {
            context,
            user_id: user.id(),
        },
    })
}

/// A change of the account that overtook the first password asks for a new sign-in.
const fn not_stored(error: ProfileError) -> SetPasswordError {
    match error {
        ProfileError::CredentialsChanged => {
            SetPasswordError::StepUp(StepUpError::ReauthenticationRequired)
        }
        other @ (ProfileError::Events(_)
        | ProfileError::MailLimit(_)
        | ProfileError::Unavailable) => SetPasswordError::Store(other),
    }
}

#[async_trait::async_trait]
impl CommandHandler<SetPassword> for SetPasswordHandler {
    async fn handle(&self, command: SetPassword) -> Result<(), SetPasswordError> {
        let caller = (
            Some(command.caller.subject().to_owned()),
            command.caller.session_id().map(str::to_owned),
        );
        let client_address = command.client_address.clone();
        self.set(command).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.0.as_deref(),
                caller.1.as_deref(),
                &client_address,
                error.refusal(),
            );
        })
    }
}

impl SetPasswordError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::StepUp(error) => error.refusal(),
            Self::NotFound
            | Self::AlreadySet(..)
            | Self::Hashing(..)
            | Self::Users(..)
            | Self::Store(..) => None,
        }
    }
}

#[cfg(test)]
mod tests;
