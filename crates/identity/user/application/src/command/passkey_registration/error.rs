//! Why a passkey registration failed.

use user_domain::passkey::{PasskeyError, PasskeyEventsFailed, PasskeyStoreError};
use user_domain::user::UserRepositoryError;

use crate::step_up::StepUpError;

/// A registration could not be started or completed.
#[derive(Debug, thiserror::Error)]
pub enum PasskeyRegistrationError {
    /// The caller does not hold `ROLE_USER`: `is_granted('ROLE_USER')` of the PHP operation.
    #[error("access denied")]
    Forbidden,
    /// The token names no account (`resolveAuthenticated`).
    #[error("Authentication required.")]
    Unauthenticated,
    /// The account is not confirmed: a passkey is added only to an account whose owner proved the
    /// address (SEC-02).
    #[error("Confirm your e-mail address before you register a passkey.")]
    AccountUnconfirmed,
    /// The step-up check refused the start: the sign-in is not recent.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The challenge is unknown, claimed, expired, issued to another user or not of a
    /// registration.
    #[error("Invalid or expired passkey challenge.")]
    InvalidChallenge,
    /// A credential with the same credential id is stored already.
    #[error("Passkey credential is already registered.")]
    CredentialTaken,
    /// The credential is not valid, or the ceremony could not be built.
    #[error(transparent)]
    Passkey(#[from] PasskeyError),
    /// A store failed or the options are not JSON.
    #[error("the passkey registration failed")]
    Failed(#[source] PasskeyRegistrationFailure),
}

impl PasskeyRegistrationError {
    /// The stable code of [`PasskeyRegistrationError::AccountUnconfirmed`], the one of the social
    /// link.
    pub const ACCOUNT_UNCONFIRMED_CODE: &'static str = "account_unconfirmed";

    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::Unauthenticated => Some("unauthenticated"),
            Self::AccountUnconfirmed => Some("account_unconfirmed"),
            Self::StepUp(error) => error.refusal(),
            Self::InvalidChallenge
            | Self::CredentialTaken
            | Self::Passkey(..)
            | Self::Failed(..) => None,
        }
    }
}

/// What failed behind a [`PasskeyRegistrationError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum PasskeyRegistrationFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The challenge or the credential store failed.
    #[error("the passkey store failed")]
    Store(#[source] PasskeyStoreError),
    /// The event of the registration could not be built or stored.
    #[error("the registration event could not be stored")]
    Events(#[source] PasskeyEventsFailed),
    /// The options of the verifier are not JSON.
    #[error("the creation options are not JSON: {0}")]
    Options(String),
}

impl From<PasskeyRegistrationFailure> for PasskeyRegistrationError {
    fn from(failure: PasskeyRegistrationFailure) -> Self {
        Self::Failed(failure)
    }
}

impl From<PasskeyStoreError> for PasskeyRegistrationError {
    fn from(error: PasskeyStoreError) -> Self {
        Self::Failed(PasskeyRegistrationFailure::Store(error))
    }
}

impl From<UserRepositoryError> for PasskeyRegistrationError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(PasskeyRegistrationFailure::Users(error))
    }
}

impl From<PasskeyEventsFailed> for PasskeyRegistrationError {
    fn from(error: PasskeyEventsFailed) -> Self {
        Self::Failed(PasskeyRegistrationFailure::Events(error))
    }
}
