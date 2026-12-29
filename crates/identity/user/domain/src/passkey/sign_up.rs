//! The port that stores a passkey sign-up: the account, its credential and its session, all or
//! nothing.
//!
//! The PHP service saved the credential, then the account, then the session, and deleted what it
//! had saved when a later step failed. Here one transaction does it, so no failure can leave an
//! account without its credential, or a credential or session without its account.

use shared_domain::{Classified, ErrorClass};

use super::PasskeyCredential;
use crate::confirmation::{Registration, SignupMailLimitReached};
use crate::session::{RefreshToken, Session};

/// Everything one passkey sign-up writes in one transaction.
#[derive(Debug)]
pub struct PasskeySignUp {
    /// The new account with its confirmation token, outbox rows and mail intents, as a password
    /// registration stores them.
    pub registration: Registration,
    /// The credential the authenticator created.
    pub credential: PasskeyCredential,
    /// The challenge of the ceremony, which the sign-up removes.
    pub challenge_id: String,
    /// The session the new account starts with.
    pub session: Session,
    /// The first refresh token of the session.
    pub refresh_token: RefreshToken,
}

/// Why a sign-up could not be stored; nothing is stored in any of the cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasskeySignUpStoreError {
    /// Another account owns the normalised address.
    #[error("Email is already registered.")]
    DuplicateEmail,
    /// A credential with the same credential id is stored already.
    #[error("Passkey credential is already registered.")]
    DuplicateCredential,
    /// The sign-up mails of the day are used up.
    #[error(transparent)]
    MailLimit(#[from] SignupMailLimitReached),
    /// The store could not answer.
    #[error("the passkey sign-up store is unavailable")]
    Unavailable,
}

impl Classified for PasskeySignUpStoreError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::DuplicateEmail | Self::DuplicateCredential => ErrorClass::Conflict,
            Self::MailLimit(_) | Self::Unavailable => ErrorClass::Transient,
        }
    }
}

/// Stores passkey sign-ups.
#[async_trait::async_trait]
pub trait PasskeySignUpStore: std::fmt::Debug + Send + Sync {
    /// Inserts the account, its token, outbox rows and mail intents, the credential, the session
    /// and its refresh token, and deletes the challenge, in one transaction.
    ///
    /// # Errors
    ///
    /// [`PasskeySignUpStoreError::DuplicateEmail`] when another account owns the normalised
    /// address, [`PasskeySignUpStoreError::DuplicateCredential`] when the credential id is taken,
    /// [`PasskeySignUpStoreError::MailLimit`] when the sign-up mails of the day are used up and
    /// [`PasskeySignUpStoreError::Unavailable`] when the store fails.
    async fn complete(&self, sign_up: &PasskeySignUp) -> Result<(), PasskeySignUpStoreError>;
}

#[cfg(test)]
mod tests;
