//! The lockout of an account after repeated failed sign-ins.
//!
//! The PHP rule: every failed sign-in of an e-mail address counts inside a window; the attempt that
//! reaches the limit locks the account for a fixed time. While the lock stands, failures are not
//! counted and not even a correct password is accepted. A successful sign-in forgets the count.
//! The counters live in a key-value store that expires keys; an unreachable store refuses the
//! sign-in (it fails closed).

use std::time::Duration;

use shared_domain::{Classified, ErrorClass};

/// The PHP limit of failed sign-ins that locks the account.
pub const MAX_ATTEMPTS: u32 = 20;

/// The PHP window in which failed sign-ins count.
pub const ATTEMPT_WINDOW: Duration = Duration::from_hours(1);

/// The PHP time an account stays locked.
pub const LOCK_DURATION: Duration = Duration::from_mins(15);

/// The numbers of the lockout rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockoutPolicy {
    /// How many failures inside the window lock the account.
    pub max_attempts: u32,
    /// How long a failure counts; the first failure starts the window and later ones never extend it.
    pub attempt_window: Duration,
    /// How long a locked account stays locked; the lock is never extended.
    pub lock_duration: Duration,
}

impl Default for LockoutPolicy {
    fn default() -> Self {
        Self {
            max_attempts: MAX_ATTEMPTS,
            attempt_window: ATTEMPT_WINDOW,
            lock_duration: LOCK_DURATION,
        }
    }
}

/// The store of the counters could not answer, so the sign-in cannot be decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the lockout store is unavailable; retry after {retry_after:?}")]
pub struct LockoutStoreError {
    /// How long a client should wait before it tries again (the `Retry-After` hint).
    pub retry_after: Duration,
}

impl Classified for LockoutStoreError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Transient
    }
}

/// Counts the failed sign-ins of an account and holds its lock.
///
/// `email` is always the normalised address (trimmed, lower case), so every spelling of an address
/// shares one counter.
#[async_trait::async_trait]
pub trait LockoutStore: std::fmt::Debug + Send + Sync {
    /// The numbers this store applies.
    fn policy(&self) -> LockoutPolicy;

    /// Whether the account of `email` is locked.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn is_locked(&self, email: &str) -> Result<bool, LockoutStoreError>;

    /// Counts one failed sign-in and answers whether the account is locked now.
    ///
    /// While a lock stands the failure is not counted. The failure that reaches the limit sets the
    /// lock once and restarts the count.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn record_failure(&self, email: &str) -> Result<bool, LockoutStoreError>;

    /// Forgets the failures and the lock of `email`.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn clear(&self, email: &str) -> Result<(), LockoutStoreError>;
}

#[cfg(test)]
mod tests;
