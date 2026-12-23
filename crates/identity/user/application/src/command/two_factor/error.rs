//! Why a two-factor use case failed.

use std::time::Duration;

use shared_application::outbox::EnvelopeError;
use user_domain::credential::{CipherError, HashingFailed};
use user_domain::lockout::LockoutStoreError;
use user_domain::session::SessionStoreError;
use user_domain::two_factor::{EnrollmentError, TwoFactorStoreError};
use user_domain::user::UserRepositoryError;

use crate::command::sign_in::HASHER_BUSY_RETRY_AFTER;

/// A two-factor use case did not succeed. The messages are the PHP ones (`User::TWO_FACTOR_*`).
#[derive(Debug, thiserror::Error)]
pub enum TwoFactorError {
    /// The account of the access token does not exist.
    #[error("Authentication required.")]
    AuthenticationRequired,
    /// The access token has no `ROLE_USER` (`is_granted('ROLE_USER')`).
    #[error("Access Denied.")]
    AccessDenied,
    /// The account is not confirmed: a second factor is set up only on an account whose owner
    /// proved the address (SEC-02).
    #[error("Confirm your e-mail address before you set up two-factor authentication.")]
    AccountUnconfirmed,
    /// Two-factor authentication is on already.
    #[error("Two-factor authentication is already enabled.")]
    AlreadyEnabled,
    /// Two-factor authentication is not on.
    #[error("Two-factor authentication is not enabled.")]
    NotEnabled,
    /// The account never asked for a secret.
    #[error("Two-factor setup not initiated.")]
    SetupNotInitiated,
    /// The code does not match.
    #[error("Invalid two-factor code.")]
    CodeInvalid,
    /// Too many wrong codes of the account: its second factor is locked until the lock ends.
    #[error("Too many two-factor attempts. Try again later.")]
    TooManyAttempts {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// The session was opened too long ago for a sensitive change.
    #[error("Re-authentication required.")]
    ReauthenticationRequired,
    /// The queue of the hasher is full: the code was not looked at, and the client may retry.
    #[error("The service is temporarily unavailable. Please try again later.")]
    Unavailable {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// A store, the hasher or the cipher failed.
    #[error("the two-factor change failed")]
    Failed(#[source] TwoFactorFailure),
}

impl TwoFactorError {
    /// The stable code of [`TwoFactorError::AccountUnconfirmed`], the one of the social link.
    pub const ACCOUNT_UNCONFIRMED_CODE: &'static str = "account_unconfirmed";
    /// The stable code of [`TwoFactorError::AlreadyEnabled`].
    pub const ALREADY_ENABLED_CODE: &'static str = "TWO_FACTOR_ALREADY_ENABLED";
    /// The stable code of [`TwoFactorError::NotEnabled`].
    pub const NOT_ENABLED_CODE: &'static str = "TWO_FACTOR_NOT_ENABLED";
    /// The stable code of [`TwoFactorError::SetupNotInitiated`].
    pub const SETUP_NOT_INITIATED_CODE: &'static str = "TWO_FACTOR_SETUP_NOT_INITIATED";
    /// The stable code of [`TwoFactorError::CodeInvalid`].
    pub const CODE_INVALID_CODE: &'static str = "TWO_FACTOR_CODE_INVALID";
    /// The stable code of [`TwoFactorError::TooManyAttempts`].
    pub const TOO_MANY_ATTEMPTS_CODE: &'static str = "TWO_FACTOR_TOO_MANY_ATTEMPTS";
    /// The stable code of [`TwoFactorError::ReauthenticationRequired`].
    pub const REAUTHENTICATION_REQUIRED_CODE: &'static str = "REAUTHENTICATION_REQUIRED";

    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::AuthenticationRequired => Some("unauthenticated"),
            Self::AccessDenied => Some("forbidden"),
            Self::ReauthenticationRequired => Some("reauthentication_required"),
            Self::AccountUnconfirmed => Some("account_unconfirmed"),
            Self::TooManyAttempts { .. } => Some("second_factor_locked"),
            Self::AlreadyEnabled
            | Self::NotEnabled
            | Self::SetupNotInitiated
            | Self::CodeInvalid
            | Self::Unavailable { .. }
            | Self::Failed(..) => None,
        }
    }
}

/// What failed behind a [`TwoFactorError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum TwoFactorFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The recovery-code store failed.
    #[error("the two-factor store failed")]
    Store(#[source] TwoFactorStoreError),
    /// The session store failed.
    #[error("the session store failed")]
    Sessions(#[source] SessionStoreError),
    /// The store of the wrong-code counters could not answer.
    #[error("the second-factor lockout store failed")]
    Lockout(#[source] LockoutStoreError),
    /// A recovery code could not be hashed or checked.
    #[error("the recovery-code hasher failed")]
    Hashing(#[source] HashingFailed),
    /// The secret could not be encrypted.
    #[error("the secret could not be encrypted")]
    Cipher(#[source] CipherError),
    /// The change could not be stored.
    #[error("the change could not be stored")]
    Enrollment(#[source] EnrollmentError),
    /// An event could not be put in an envelope.
    #[error("an event could not be written")]
    Event(#[source] EnvelopeError),
}

impl From<UserRepositoryError> for TwoFactorError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(TwoFactorFailure::Users(error))
    }
}

impl From<TwoFactorStoreError> for TwoFactorError {
    fn from(error: TwoFactorStoreError) -> Self {
        Self::Failed(TwoFactorFailure::Store(error))
    }
}

impl From<SessionStoreError> for TwoFactorError {
    fn from(error: SessionStoreError) -> Self {
        Self::Failed(TwoFactorFailure::Sessions(error))
    }
}

impl From<LockoutStoreError> for TwoFactorError {
    fn from(error: LockoutStoreError) -> Self {
        Self::Failed(TwoFactorFailure::Lockout(error))
    }
}

impl From<HashingFailed> for TwoFactorError {
    fn from(error: HashingFailed) -> Self {
        if error.is_busy() {
            Self::Unavailable {
                retry_after: HASHER_BUSY_RETRY_AFTER,
            }
        } else {
            Self::Failed(TwoFactorFailure::Hashing(error))
        }
    }
}

impl From<CipherError> for TwoFactorError {
    fn from(error: CipherError) -> Self {
        Self::Failed(TwoFactorFailure::Cipher(error))
    }
}

impl From<EnrollmentError> for TwoFactorError {
    fn from(error: EnrollmentError) -> Self {
        match error {
            EnrollmentError::AlreadyEnabled => Self::AlreadyEnabled,
            EnrollmentError::CredentialsChanged => Self::AuthenticationRequired,
            EnrollmentError::NotEnabled => Self::NotEnabled,
            other @ (EnrollmentError::Events(_) | EnrollmentError::Unavailable) => {
                Self::Failed(TwoFactorFailure::Enrollment(other))
            }
        }
    }
}

impl From<EnvelopeError> for TwoFactorError {
    fn from(error: EnvelopeError) -> Self {
        Self::Failed(TwoFactorFailure::Event(error))
    }
}

#[cfg(test)]
mod tests;
