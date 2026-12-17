//! The registry of the hooks that run when a password reset is confirmed.
//!
//! A story that keeps credentials of a user in a table of its own (the passkeys) registers a
//! [`CredentialResetHook`] here, and the confirmation runs it in the transaction that replaces the
//! password, so that a reset leaves no credential behind that the old password protected.

use std::sync::Arc;

pub use user_domain::password_reset::CredentialResetHook;

/// The hooks to run when a password reset is confirmed, in the order they were registered.
#[derive(Debug, Clone, Default)]
pub struct CredentialResetHooks {
    hooks: Vec<Arc<dyn CredentialResetHook>>,
}

impl CredentialResetHooks {
    /// A registry without hooks.
    #[must_use]
    pub const fn new() -> Self {
        Self { hooks: Vec::new() }
    }

    /// The registry with `hook` added after the ones already there.
    #[must_use]
    pub fn with(mut self, hook: Arc<dyn CredentialResetHook>) -> Self {
        self.hooks.push(hook);
        self
    }

    /// The registered hooks.
    #[must_use]
    pub fn all(&self) -> &[Arc<dyn CredentialResetHook>] {
        &self.hooks
    }
}

#[cfg(test)]
mod tests;
