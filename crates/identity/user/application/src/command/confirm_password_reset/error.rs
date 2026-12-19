//! Why a password reset could not be confirmed.

use shared_application::outbox::EnvelopeError;
use user_domain::credential::HashingFailed;
use user_domain::password_reset::{ConfirmationError, TokenRefusal};
use user_domain::user::UserRepositoryError;

/// A password reset could not be confirmed.
#[derive(Debug, thiserror::Error)]
pub enum ConfirmPasswordResetError {
    /// The token cannot be used: unknown, expired or used.
    #[error(transparent)]
    Token(#[from] TokenRefusal),
    /// The account of the token does not exist.
    #[error("User not found")]
    UserNotFound,
    /// The users could not be read.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// The new password could not be hashed.
    #[error("the new password could not be hashed")]
    Hashing(#[source] HashingFailed),
    /// An event of the confirmation could not be put in an envelope.
    #[error("an event of the password reset could not be written")]
    Event(#[source] EnvelopeError),
    /// The confirmation could not be stored.
    #[error("the password reset could not be stored")]
    Store(#[source] ConfirmationError),
}

impl ConfirmPasswordResetError {
    /// The code of an unknown token.
    pub const TOKEN_NOT_FOUND_CODE: &'static str = "PASSWORD_RESET_TOKEN_NOT_FOUND";
    /// The code of an expired token.
    pub const TOKEN_EXPIRED_CODE: &'static str = "PASSWORD_RESET_TOKEN_EXPIRED";
    /// The code of a used token.
    pub const TOKEN_ALREADY_USED_CODE: &'static str = "PASSWORD_RESET_TOKEN_ALREADY_USED";
    /// The code of a missing account.
    pub const USER_NOT_FOUND_CODE: &'static str = "USER_NOT_FOUND";

    /// The translation template of an unknown token.
    pub const TOKEN_NOT_FOUND_TEMPLATE: &'static str = "error.password-reset-token-not-found";
    /// The translation template of an expired token.
    pub const TOKEN_EXPIRED_TEMPLATE: &'static str = "error.password-reset-token-expired";
    /// The translation template of a used token.
    pub const TOKEN_ALREADY_USED_TEMPLATE: &'static str = "error.password-reset-token-already-used";
    /// The translation template of a missing account.
    pub const USER_NOT_FOUND_TEMPLATE: &'static str = "error.user-not-found";
}

impl From<UserRepositoryError> for ConfirmPasswordResetError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Users(error)
    }
}

impl From<HashingFailed> for ConfirmPasswordResetError {
    fn from(error: HashingFailed) -> Self {
        Self::Hashing(error)
    }
}

impl From<ConfirmationError> for ConfirmPasswordResetError {
    /// A refused token and a missing account keep their meaning; any other failure is a store
    /// failure.
    fn from(error: ConfirmationError) -> Self {
        match error {
            ConfirmationError::Refused(refusal) => Self::Token(refusal),
            ConfirmationError::UserGone => Self::UserNotFound,
            failure @ (ConfirmationError::Unavailable | ConfirmationError::Hook(_)) => {
                Self::Store(failure)
            }
        }
    }
}

#[cfg(test)]
mod tests;
