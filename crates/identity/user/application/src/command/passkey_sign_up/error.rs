//! Why a passkey sign-up failed.

use shared_application::outbox::EnvelopeError;
use user_domain::access_token::IssueFailed;
use user_domain::confirmation::SignupMailLimitReached;
use user_domain::credential::HashingFailed;
use user_domain::passkey::{PasskeyError, PasskeySignUpStoreError, PasskeyStoreError};
use user_domain::user::UserRepositoryError;

/// A sign-up could not be started or completed.
#[derive(Debug, thiserror::Error)]
pub enum PasskeySignUpError {
    /// An account owns the address.
    #[error("Email is already registered.")]
    EmailTaken,
    /// A credential with the same credential id is stored already.
    #[error("Passkey credential is already registered.")]
    CredentialTaken,
    /// The sign-up mails of the day are used up.
    #[error(transparent)]
    MailLimit(SignupMailLimitReached),
    /// The challenge is unknown, claimed, expired or not of a sign-up.
    #[error("Invalid or expired passkey challenge.")]
    InvalidChallenge,
    /// The credential is not valid, or the ceremony could not be built.
    #[error(transparent)]
    Passkey(#[from] PasskeyError),
    /// A store, the hasher or the signer failed.
    #[error("the passkey sign-up failed")]
    Failed(#[source] PasskeySignUpFailure),
}

/// What failed behind a [`PasskeySignUpError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum PasskeySignUpFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The challenge store failed.
    #[error("the challenge store failed")]
    Challenges(#[source] PasskeyStoreError),
    /// The sign-up could not be stored.
    #[error("the sign-up could not be stored")]
    Store(#[source] PasskeyStoreError),
    /// The password nobody knows could not be hashed.
    #[error("the password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// The event of the registration could not be put in an envelope.
    #[error("the event of the registration could not be written")]
    Event(#[source] EnvelopeError),
    /// The access token could not be signed.
    #[error("the access token could not be signed")]
    Signing(#[source] IssueFailed),
    /// The options of the verifier are not JSON.
    #[error("the creation options are not JSON: {0}")]
    Options(String),
}

impl From<PasskeySignUpFailure> for PasskeySignUpError {
    fn from(failure: PasskeySignUpFailure) -> Self {
        Self::Failed(failure)
    }
}

impl From<PasskeySignUpStoreError> for PasskeySignUpError {
    fn from(error: PasskeySignUpStoreError) -> Self {
        match error {
            PasskeySignUpStoreError::DuplicateEmail => Self::EmailTaken,
            PasskeySignUpStoreError::DuplicateCredential => Self::CredentialTaken,
            PasskeySignUpStoreError::MailLimit(reached) => Self::MailLimit(reached),
            PasskeySignUpStoreError::Unavailable => {
                Self::Failed(PasskeySignUpFailure::Store(PasskeyStoreError))
            }
        }
    }
}
