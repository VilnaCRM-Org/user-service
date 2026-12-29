//! The port that stores a profile update with everything that goes with it, in one transaction.
//!
//! The PHP handler saved the account, revoked the other sessions and published the events one
//! after the other. The port fixes one unit of work: the account, the revocation of the other
//! sessions when the password changed, the request of an e-mail change with the mails that carry
//! its tokens, and the envelopes of the events are stored together or not at all.

use std::time::{Duration, SystemTime};

use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Classified, ErrorClass};

use crate::confirmation::SignupMailLimitReached;
use crate::email_change::EmailChangeWrite;
use crate::session::RevokedCount;
use crate::user::User;

/// An event could not be put in an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an event of the profile update could not be written")]
pub struct EventsFailed;

/// Why an update was not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// An event could not be written, so nothing was stored.
    #[error(transparent)]
    Events(#[from] EventsFailed),
    /// The password or the address of the account is no longer the one that the update checked,
    /// so nothing was stored.
    #[error("the credentials of the account changed during the update")]
    CredentialsChanged,
    /// The confirmation mails of the day are used up, so the address change was not stored.
    #[error(transparent)]
    MailLimit(#[from] SignupMailLimitReached),
    /// The store failed, so nothing was stored.
    #[error("the profile store is unavailable")]
    Unavailable,
}

impl Classified for ProfileError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Events(_) => ErrorClass::Internal,
            Self::CredentialsChanged => ErrorClass::Conflict,
            Self::MailLimit(_) | Self::Unavailable => ErrorClass::Transient,
        }
    }
}

/// Why an account may not ask for the change of its address now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EmailChangeRefusal {
    /// The account or the client asked too often.
    #[error(transparent)]
    Reached(#[from] SignupMailLimitReached),
    /// The counts cannot be reached, so the change is not let through.
    #[error("the limits of the address changes are unavailable")]
    Unavailable {
        /// How long the client should wait before it tries again.
        retry_after: Duration,
    },
}

/// Counts the requested address changes: each one orders mails that the owner of an account could
/// otherwise repeat until the mails of the day are used up.
#[async_trait::async_trait]
pub trait EmailChangeLimiter: std::fmt::Debug + Send + Sync {
    /// Takes one change of the account `user_id`, asked for from `client_address`.
    ///
    /// # Errors
    ///
    /// [`EmailChangeRefusal`] when a limit is used up or cannot be read.
    async fn admit(&self, user_id: &str, client_address: &str) -> Result<(), EmailChangeRefusal>;
}

/// The sessions that a password change signs out: every session of the user but the current one.
#[derive(Debug, Clone, Copy)]
pub struct OtherSessions<'a> {
    /// The session that stays signed in; a token without a session keeps none.
    pub keep_session_id: Option<&'a str>,
    /// When the sessions are revoked.
    pub at: SystemTime,
}

/// What an update writes.
#[derive(Debug, Clone, Copy)]
pub struct ProfileChange<'a> {
    /// The account, as it is after the update.
    pub user: &'a User,
    /// The account as it was read, when the update rests on a check of its password or its
    /// address: the store refuses once either differs in the stored row.
    pub checked: Option<&'a User>,
    /// The sessions to revoke with the reason `password_change`; `None` when the password stayed.
    pub revoke_others: Option<OtherSessions<'a>>,
    /// What the update does to the pending e-mail change of the account.
    pub email_change: EmailChangeWrite<'a>,
}

/// The envelopes of the events of an update, once the number of revoked sessions is known.
pub type ProfileEvents<'a> =
    &'a (dyn Fn(RevokedCount) -> Result<Vec<OutboxMessage>, EventsFailed> + Send + Sync);

/// Stores the profile updates of an account.
#[async_trait::async_trait]
pub trait ProfileStore: std::fmt::Debug + Send + Sync {
    /// Stores the account, revokes the other sessions and their refresh tokens when the change
    /// asks for it, and appends the envelopes that `events` builds from the revocation, in one
    /// transaction.
    ///
    /// # Errors
    ///
    /// [`ProfileError::Events`] when `events` fails, [`ProfileError::CredentialsChanged`] when the
    /// account no longer has the password or the address of `checked`,
    /// [`ProfileError::MailLimit`] when the mails of an address change are over a daily limit and
    /// [`ProfileError::Unavailable`] when the store fails; nothing is stored then.
    async fn store(
        &self,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<(), ProfileError>;
}

#[cfg(test)]
mod tests;
