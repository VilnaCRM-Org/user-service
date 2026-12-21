//! Whether an address belongs to another account than the one that is updated
//! (`UniqueEmailConstraintValidator` with the identifier of the current user).
//!
//! The address is compared trimmed and in lower case, as the unique index of the store does. The
//! account that is updated may keep its own address, in any letter case.

use std::sync::Arc;

use shared_domain::{Query, QueryHandler, Uuid};
use user_domain::user::{UserRepository, normalize_email};

use crate::error::UserReadError;

/// Asks whether `email` is taken by an account other than `except_user_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailTakenByOther {
    /// The address as the client wrote it.
    pub email: String,
    /// The identifier of the account that is updated.
    pub except_user_id: String,
}

impl Query for EmailTakenByOther {
    type Output = bool;
    type Error = UserReadError;
    const NAME: &'static str = "EmailTakenByOther";
}

/// Handles [`EmailTakenByOther`].
#[derive(Debug, Clone)]
pub struct EmailTakenByOtherHandler {
    users: Arc<dyn UserRepository>,
}

impl EmailTakenByOtherHandler {
    /// The handler over `users`.
    #[must_use]
    pub fn new(users: Arc<dyn UserRepository>) -> Self {
        Self { users }
    }

    async fn taken(&self, query: &EmailTakenByOther) -> Result<bool, UserReadError> {
        let normalized = normalize_email(&query.email);
        if normalized.is_empty() {
            return Ok(false);
        }
        let current = Uuid::parse(&query.except_user_id).ok();
        let owners = self
            .users
            .find_by_email_case_insensitive(&normalized)
            .await
            .map_err(UserReadError::Unavailable)?;
        Ok(owners.iter().any(|owner| Some(owner.id()) != current))
    }
}

#[async_trait::async_trait]
impl QueryHandler<EmailTakenByOther> for EmailTakenByOtherHandler {
    async fn handle(&self, query: EmailTakenByOther) -> Result<bool, UserReadError> {
        self.taken(&query).await
    }
}

#[cfg(test)]
mod tests;
