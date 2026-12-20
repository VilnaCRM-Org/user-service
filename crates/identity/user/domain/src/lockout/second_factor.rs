//! The lockout of the second factor of an account.
//!
//! A pending sign-in step ends after five wrong codes, but a guesser can open a new step with the
//! password as often as it likes. This count follows the account instead of the step: wrong
//! second-factor codes of every pending step, of the step-up checks and of the disabling of the
//! factor add up inside a window, and the failure that reaches the limit locks the second factor of
//! the account for the lock time (security finding SEC-32). While the lock stands every check is
//! refused before the code is looked at; a correct code forgets the count.

use std::time::Duration;

use super::LockoutStoreError;

/// The limit of wrong second-factor codes of one account that locks its second factor.
pub const MAX_FAILURES: u32 = 10;

/// The window in which wrong codes count, and the time the second factor stays locked.
pub const WINDOW: Duration = Duration::from_mins(15);

/// The numbers of the second-factor lockout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecondFactorPolicy {
    /// How many wrong codes inside the window lock the second factor.
    pub max_failures: u32,
    /// How long a wrong code counts, from the first one, and how long the lock stands.
    pub window: Duration,
}

impl Default for SecondFactorPolicy {
    fn default() -> Self {
        Self {
            max_failures: MAX_FAILURES,
            window: WINDOW,
        }
    }
}

/// What counting a wrong code did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutcome {
    /// The code was counted and the second factor is open still.
    Counted,
    /// The second factor is locked. `fresh` is true for exactly one of any number of failures that
    /// race for the lock: the one that owes the owner a notification.
    Locked {
        /// Whether this failure is the one that tells the owner.
        fresh: bool,
    },
}

/// Counts the wrong second-factor codes of an account and holds its lock.
#[async_trait::async_trait]
pub trait SecondFactorGuard: std::fmt::Debug + Send + Sync {
    /// The numbers this guard applies.
    fn policy(&self) -> SecondFactorPolicy;

    /// Whether the second factor of the account `user_id` is locked.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn is_locked(&self, user_id: &str) -> Result<bool, LockoutStoreError>;

    /// Counts one wrong code of the account and says what came of it. While a lock stands nothing
    /// is counted.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn record_failure(&self, user_id: &str) -> Result<FailureOutcome, LockoutStoreError>;

    /// Forgets the count of the account after a correct code. A lock that stands is left.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn clear(&self, user_id: &str) -> Result<(), LockoutStoreError>;
}

#[cfg(test)]
mod tests;
