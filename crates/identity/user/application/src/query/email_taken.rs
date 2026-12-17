//! Whether an address belongs to an account already (`UniqueEmailConstraintValidator`).
//!
//! The address is compared trimmed and in lower case, as the unique index of the store does, so an
//! address that is empty after trimming is never taken: the not-blank rule answers for it.

use std::sync::Arc;

use shared_domain::{Query, QueryHandler};
use user_domain::user::{UserRepository, normalize_email};

use crate::error::UserReadError;

/// Asks whether `email` is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailTaken {
    /// The address as the client wrote it.
    pub email: String,
}

impl Query for EmailTaken {
    type Output = bool;
    type Error = UserReadError;
    const NAME: &'static str = "EmailTaken";
}

/// Handles [`EmailTaken`].
#[derive(Debug, Clone)]
pub struct EmailTakenHandler {
    users: Arc<dyn UserRepository>,
}

impl EmailTakenHandler {
    /// The handler over `users`.
    #[must_use]
    pub fn new(users: Arc<dyn UserRepository>) -> Self {
        Self { users }
    }

    async fn taken(&self, email: &str) -> Result<bool, UserReadError> {
        let normalized = normalize_email(email);
        if normalized.is_empty() {
            return Ok(false);
        }
        let owners = self
            .users
            .find_by_email_case_insensitive(&normalized)
            .await
            .map_err(UserReadError::Unavailable)?;
        Ok(!owners.is_empty())
    }
}

#[async_trait::async_trait]
impl QueryHandler<EmailTaken> for EmailTakenHandler {
    async fn handle(&self, query: EmailTaken) -> Result<bool, UserReadError> {
        self.taken(&query.email).await
    }
}

#[cfg(test)]
mod tests;
