//! The port that turns two-factor authentication on and off with everything that goes with it, in
//! one transaction.
//!
//! The PHP service wrote the account, the recovery codes, the revoked sessions and the events one
//! after the other, so a failure in between left a half-enabled account. The port fixes one unit
//! of work for each direction: all of it is stored or none of it is.

use std::time::SystemTime;

use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Classified, ErrorClass};

use super::recovery_code::RecoveryCode;
use crate::session::RevokedCount;
use crate::user::User;

/// An event could not be put in an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an event of the two-factor change could not be written")]
pub struct EventsFailed;

/// Why a change was not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnrollmentError {
    /// An event could not be written, so nothing was stored.
    #[error(transparent)]
    Events(#[from] EventsFailed),
    /// The store failed, so nothing was stored.
    #[error("the two-factor enrollment store is unavailable")]
    Unavailable,
    /// Two-factor authentication was already on when the change reached the store: another
    /// confirmation of the same account won, so nothing was stored.
    #[error("two-factor authentication is already enabled")]
    AlreadyEnabled,
    /// The password of the account is not the one of the copy that the change was made from: a
    /// reset or another change committed in between, so nothing was stored.
    #[error("the password of the account changed during the two-factor change")]
    CredentialsChanged,
    /// Two-factor authentication was off when new recovery codes reached the store.
    #[error("two-factor authentication is not enabled")]
    NotEnabled,
}

impl Classified for EnrollmentError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Events(_) => ErrorClass::Internal,
            Self::Unavailable => ErrorClass::Transient,
            Self::AlreadyEnabled | Self::CredentialsChanged | Self::NotEnabled => {
                ErrorClass::Conflict
            }
        }
    }
}

/// What turning two-factor authentication on writes.
#[derive(Debug, Clone, Copy)]
pub struct Enabling<'a> {
    /// The account, with two-factor authentication on.
    pub user: &'a User,
    /// The new batch of recovery codes, as hashes.
    pub codes: &'a [RecoveryCode],
    /// The session that stays signed in; every other one of the user is revoked.
    pub keep_session_id: Option<&'a str>,
    /// When the sessions are revoked.
    pub at: SystemTime,
}

/// The envelopes of the events of an enabling, once the number of revoked sessions is known.
pub type EnablingEvents<'a> =
    &'a (dyn Fn(RevokedCount) -> Result<Vec<OutboxMessage>, EventsFailed> + Send + Sync);

/// Stores the two-factor changes of an account.
#[async_trait::async_trait]
pub trait TwoFactorEnrollment: std::fmt::Debug + Send + Sync {
    /// Stores the secret of a setup that awaits its confirmation, and no other column of the
    /// account than those of the second factor.
    ///
    /// # Errors
    ///
    /// [`EnrollmentError::AlreadyEnabled`] when two-factor authentication is on by now,
    /// [`EnrollmentError::CredentialsChanged`] when the password changed since the account was
    /// read and [`EnrollmentError::Unavailable`] when the store fails.
    async fn set_up(&self, user: &User) -> Result<(), EnrollmentError>;

    /// Replaces every recovery code of the account with `codes`.
    ///
    /// # Errors
    ///
    /// [`EnrollmentError::NotEnabled`] when two-factor authentication is off by now,
    /// [`EnrollmentError::CredentialsChanged`] when the password changed since the account was
    /// read and [`EnrollmentError::Unavailable`] when the store fails.
    async fn replace_codes(
        &self,
        user: &User,
        codes: &[RecoveryCode],
    ) -> Result<(), EnrollmentError>;

    /// Stores the account, replaces its recovery codes, revokes its other sessions with the reason
    /// `two_factor_enabled` and appends the envelopes that `events` builds from the revocation, in
    /// one transaction.
    ///
    /// # Errors
    ///
    /// [`EnrollmentError::Events`] when `events` fails, [`EnrollmentError::AlreadyEnabled`] when
    /// two-factor authentication was already on (another confirmation of the account won),
    /// [`EnrollmentError::CredentialsChanged`] when the password changed since the account was
    /// read and
    /// [`EnrollmentError::Unavailable`] when the store fails; nothing is stored then.
    async fn enable(
        &self,
        enabling: &Enabling<'_>,
        events: EnablingEvents<'_>,
    ) -> Result<(), EnrollmentError>;

    /// Stores the second factor of the account, deletes its recovery codes and appends `events`,
    /// in one transaction.
    ///
    /// # Errors
    ///
    /// [`EnrollmentError::CredentialsChanged`] when the password changed since the account was
    /// read and [`EnrollmentError::Unavailable`] when the store fails; nothing is stored then.
    async fn disable(&self, user: &User, events: &[OutboxMessage]) -> Result<(), EnrollmentError>;
}

#[cfg(test)]
mod tests;
