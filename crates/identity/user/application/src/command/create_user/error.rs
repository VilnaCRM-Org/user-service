//! Why a registration failed.

use shared_application::outbox::EnvelopeError;
use user_domain::confirmation::{MailedWriteError, SignupMailLimitReached};
use user_domain::credential::HashingFailed;
use user_domain::user::UserRepositoryError;

/// A user could not be registered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreateUserError {
    /// Another account owns the address, compared in its normalised form.
    #[error("Email \"{email}\" is already registered")]
    DuplicateEmail {
        /// The address that was refused.
        email: String,
    },
    /// The service does not know the version of the privacy text that the visitor accepted.
    #[error("the version of the privacy text is not known")]
    UnknownPrivacyVersion,
    /// The sign-up mails of the day are used up.
    #[error(transparent)]
    MailLimit(#[from] SignupMailLimitReached),
    /// The password could not be hashed.
    #[error("the password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// The event of the registration could not be put in an envelope.
    #[error("the event of the registration could not be written")]
    Event(#[source] EnvelopeError),
    /// The store could not answer.
    #[error("the user store is unavailable")]
    Store(#[source] UserRepositoryError),
}

impl CreateUserError {
    /// The stable, machine-readable code of [`CreateUserError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_CODE: &'static str = UserRepositoryError::DUPLICATE_EMAIL_CODE;

    /// The translation template of [`CreateUserError::DuplicateEmail`].
    pub const DUPLICATE_EMAIL_TEMPLATE: &'static str =
        UserRepositoryError::DUPLICATE_EMAIL_TRANSLATION_TEMPLATE;

    /// The stable, machine-readable code of [`CreateUserError::UnknownPrivacyVersion`].
    pub const UNKNOWN_PRIVACY_VERSION_CODE: &'static str = "PRIVACY_VERSION_UNKNOWN";

    /// The key of the violation of [`CreateUserError::UnknownPrivacyVersion`].
    pub const UNKNOWN_PRIVACY_VERSION_TEMPLATE: &'static str = "privacy.version.unknown";
}

impl From<MailedWriteError> for CreateUserError {
    fn from(error: MailedWriteError) -> Self {
        match error {
            MailedWriteError::Limit(reached) => Self::MailLimit(reached),
            MailedWriteError::Store(refused) => Self::from(refused),
        }
    }
}

impl From<UserRepositoryError> for CreateUserError {
    fn from(error: UserRepositoryError) -> Self {
        match error {
            UserRepositoryError::DuplicateEmail { email } => Self::DuplicateEmail { email },
            unavailable @ UserRepositoryError::Unavailable => Self::Store(unavailable),
        }
    }
}

#[cfg(test)]
mod tests;
