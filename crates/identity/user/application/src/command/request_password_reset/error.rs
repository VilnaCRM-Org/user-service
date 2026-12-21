//! Why a request for a password reset failed.

use shared_application::outbox::EnvelopeError;
use user_domain::password_reset::{LimiterUnavailable, PasswordResetStoreError};
use user_domain::user::UserRepositoryError;

/// A password reset could not be requested.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestPasswordResetError {
    /// The address has used up its requests of the interval.
    #[error("Password reset rate limit exceeded. Please try again later.")]
    RateLimited,
    /// The limiter could not be reached.
    #[error("the password-reset limiter is unavailable")]
    Limiter(#[source] LimiterUnavailable),
    /// The users could not be read.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// An event of the request could not be put in an envelope.
    #[error("an event of the password-reset request could not be written")]
    Event(#[source] EnvelopeError),
    /// The token, its events and its mail could not be stored.
    #[error("the password-reset token could not be stored")]
    Store(#[source] PasswordResetStoreError),
}

impl RequestPasswordResetError {
    /// The stable, machine-readable code of [`RequestPasswordResetError::RateLimited`].
    pub const RATE_LIMITED_CODE: &'static str = "PASSWORD_RESET_RATE_LIMITED";

    /// The translation template of [`RequestPasswordResetError::RateLimited`].
    pub const RATE_LIMITED_TEMPLATE: &'static str = "error.password-reset-rate-limit-exceeded";
}

impl From<LimiterUnavailable> for RequestPasswordResetError {
    fn from(error: LimiterUnavailable) -> Self {
        Self::Limiter(error)
    }
}

impl From<UserRepositoryError> for RequestPasswordResetError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Users(error)
    }
}

impl From<PasswordResetStoreError> for RequestPasswordResetError {
    fn from(error: PasswordResetStoreError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
mod tests;
