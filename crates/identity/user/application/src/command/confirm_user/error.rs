//! Why a confirmation failed.

use shared_application::outbox::EnvelopeError;
use user_domain::user::UserRepositoryError;

/// An account could not be confirmed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfirmUserError {
    /// No token has the digest, or it has expired, was used already or was issued for another
    /// address than the one the account has now.
    #[error("Token not found")]
    TokenNotFound,
    /// The token names an account that no longer exists.
    #[error("User not found")]
    UserNotFound,
    /// The event of the confirmation could not be put in an envelope.
    #[error("the event of the confirmation could not be written")]
    Event(#[source] EnvelopeError),
    /// The store could not answer.
    #[error("the user store is unavailable")]
    Store(#[source] UserRepositoryError),
}

impl ConfirmUserError {
    /// The stable, machine-readable code of [`ConfirmUserError::TokenNotFound`].
    pub const TOKEN_NOT_FOUND_CODE: &'static str = "CONFIRMATION_TOKEN_NOT_FOUND";

    /// The translation template of [`ConfirmUserError::TokenNotFound`].
    pub const TOKEN_NOT_FOUND_TEMPLATE: &'static str = "error.token-not-found";

    /// The stable, machine-readable code of [`ConfirmUserError::UserNotFound`].
    pub const USER_NOT_FOUND_CODE: &'static str = "USER_NOT_FOUND";

    /// The translation template of [`ConfirmUserError::UserNotFound`].
    pub const USER_NOT_FOUND_TEMPLATE: &'static str = "error.user-not-found";
}

impl From<UserRepositoryError> for ConfirmUserError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
mod tests;
