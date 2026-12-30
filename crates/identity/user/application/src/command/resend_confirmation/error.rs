//! Why a resend failed.

use user_domain::confirmation::{MailedWriteError, ResendTooSoon, SignupMailLimitReached};
use user_domain::user::UserRepositoryError;

/// A confirmation mail could not be sent again.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResendConfirmationError {
    /// No user has the identifier.
    #[error("User not found")]
    UserNotFound,
    /// The caller is not the owner of the account.
    #[error("Access Denied.")]
    Forbidden,
    /// The wait of the last send has not passed.
    #[error("Cannot send new email too soon")]
    TooSoon(#[source] ResendTooSoon),
    /// The sign-up mails of the day are used up.
    #[error(transparent)]
    MailLimit(#[from] SignupMailLimitReached),
    /// The store could not answer.
    #[error("the user store is unavailable")]
    Store(#[source] UserRepositoryError),
}

impl ResendConfirmationError {
    /// The stable, machine-readable code of [`ResendConfirmationError::UserNotFound`].
    pub const USER_NOT_FOUND_CODE: &'static str = "USER_NOT_FOUND";

    /// The translation template of [`ResendConfirmationError::UserNotFound`].
    pub const USER_NOT_FOUND_TEMPLATE: &'static str = "error.user-not-found";
}

impl From<MailedWriteError> for ResendConfirmationError {
    fn from(error: MailedWriteError) -> Self {
        match error {
            MailedWriteError::Limit(reached) => Self::MailLimit(reached),
            MailedWriteError::Store(failed) => Self::Store(failed),
        }
    }
}

impl From<UserRepositoryError> for ResendConfirmationError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
mod tests;
