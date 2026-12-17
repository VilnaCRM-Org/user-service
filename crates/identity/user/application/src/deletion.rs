//! The registry of the cleanups that run when a user is deleted.
//!
//! A story that keeps rows of a user in a table of its own registers a
//! [`UserDeletionCleanup`] here, and the deletion runs it in the transaction that removes the
//! account.

use std::sync::Arc;

pub use user_domain::deletion::UserDeletionCleanup;

/// The cleanups to run when a user is deleted, in the order they were registered.
#[derive(Debug, Clone, Default)]
pub struct UserDeletionCleanups {
    cleanups: Vec<Arc<dyn UserDeletionCleanup>>,
}

impl UserDeletionCleanups {
    /// A registry without cleanups.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cleanups: Vec::new(),
        }
    }

    /// The registry with `cleanup` added after the ones already there.
    #[must_use]
    pub fn with(mut self, cleanup: Arc<dyn UserDeletionCleanup>) -> Self {
        self.cleanups.push(cleanup);
        self
    }

    /// The registered cleanups.
    #[must_use]
    pub fn all(&self) -> &[Arc<dyn UserDeletionCleanup>] {
        &self.cleanups
    }
}

#[cfg(test)]
mod tests;
