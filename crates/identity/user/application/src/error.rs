//! The application errors of the user reads.

use user_domain::user::UserRepositoryError;

/// A user could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UserReadError {
    /// No user has the identifier.
    #[error("user not found")]
    NotFound,
    /// The caller may not read this record: it is anonymous, lacks the role or is not the owner.
    #[error("access denied")]
    Forbidden,
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Unavailable(#[source] UserRepositoryError),
}

#[cfg(test)]
mod tests;
