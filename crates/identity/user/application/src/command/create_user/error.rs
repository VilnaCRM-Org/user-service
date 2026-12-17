//! Why a registration failed.

use shared_application::outbox::EnvelopeError;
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
