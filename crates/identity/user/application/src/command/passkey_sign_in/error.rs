//! Why a passkey sign-in failed.

use std::time::Duration;

use user_domain::lockout::LockoutStoreError;
use user_domain::passkey::{PasskeyError, PasskeyStoreError};
use user_domain::user::UserRepositoryError;

use crate::command::sign_in::SignInFailure;

/// A sign-in with a passkey could not be started or completed.
#[derive(Debug, thiserror::Error)]
pub enum PasskeySignInError {
    /// The challenge is unknown, claimed, expired or not of a sign-in.
    #[error("Invalid or expired passkey challenge.")]
    InvalidChallenge,
    /// The credential is unknown, belongs to somebody else than the challenge, or does not verify.
    #[error("Invalid passkey credential.")]
    InvalidCredential,
    /// The account changed while the sign-in ran; no session is opened.
    #[error("Invalid credentials.")]
    CredentialsChanged,
    /// The credential is not well-formed, or the ceremony could not be built.
    #[error(transparent)]
    Passkey(PasskeyError),
    /// The account of the credential is locked after too many failures.
    #[error("Account temporarily locked")]
    Locked {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// The lockout store cannot answer, so the sign-in is refused.
    #[error("the sign-in cannot be decided while the lockout store is unavailable")]
    Unavailable {
        /// How long the client should wait.
        retry_after: Duration,
    },
    /// A store or the signer failed.
    #[error("the passkey sign-in failed")]
    Failed(#[source] PasskeySignInFailure),
}

/// What failed behind a [`PasskeySignInError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum PasskeySignInFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The challenge store failed.
    #[error("the challenge store failed")]
    Challenges(#[source] PasskeyStoreError),
    /// The credential store failed.
    #[error("the credential store failed")]
    Credentials(#[source] PasskeyStoreError),
    /// The session could not be opened.
    #[error("the session could not be opened")]
    Session(#[source] SignInFailure),
    /// The step that waits for the second factor could not be stored.
    #[error("the pending second-factor step could not be stored")]
    Pending(#[source] SignInFailure),
    /// The options of the verifier are not JSON.
    #[error("the request options are not JSON: {0}")]
    Options(String),
}

impl From<PasskeySignInFailure> for PasskeySignInError {
    fn from(failure: PasskeySignInFailure) -> Self {
        if matches!(
            failure,
            PasskeySignInFailure::Session(SignInFailure::CredentialsChanged)
                | PasskeySignInFailure::Pending(SignInFailure::CredentialsChanged)
        ) {
            Self::CredentialsChanged
        } else {
            Self::Failed(failure)
        }
    }
}

impl From<PasskeyError> for PasskeySignInError {
    fn from(error: PasskeyError) -> Self {
        match error {
            PasskeyError::Rejected => Self::InvalidCredential,
            other @ (PasskeyError::BadRequest(_) | PasskeyError::Internal) => Self::Passkey(other),
        }
    }
}

impl From<LockoutStoreError> for PasskeySignInError {
    fn from(error: LockoutStoreError) -> Self {
        Self::Unavailable {
            retry_after: error.retry_after,
        }
    }
}
