//! Key-value store port.
//!
//! The atomic primitives that lockout, limits, social state and the read cache share. The Valkey
//! adapter implements it; the in-memory fake of `test-support` stands in for it in unit and
//! end-to-end tests.

use std::time::Duration;

/// A key-value operation could not be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyValueError {
    /// The store is unreachable, too slow or answered with a failure.
    #[error("the key-value store is unavailable; retry after {retry_after:?}")]
    Unavailable {
        /// How long a client should wait before it tries again (the `Retry-After` hint).
        retry_after: Duration,
    },
}

/// The counter of a window: the count after an increment and the time the window has left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// The count inside the window, including the increment that returned it.
    pub count: u64,
    /// The time left until the window ends and the counter starts over.
    pub expires_in: Duration,
}

/// The numbers of [`KeyValueStore::count_failure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureLimits {
    /// How long the count lives from its first failure.
    pub window: Duration,
    /// The count at which the lock is set.
    pub max_attempts: u64,
    /// How long the lock lives.
    pub lock_ttl: Duration,
}

/// A key-value store whose keys expire. Values are text (callers write JSON).
#[async_trait::async_trait]
pub trait KeyValueStore: std::fmt::Debug + Send + Sync {
    /// Adds one to the counter of `key` and returns the new count and the time the window has left,
    /// in one round trip. The first increment starts the window (`window` long); later increments
    /// never extend it.
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError>;

    /// Stores `value` under `key` for `ttl` unless the key is live; answers whether it stored. A
    /// live key keeps its value and its time to live.
    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError>;

    /// The live value of `key`.
    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError>;

    /// The time the live value of `key` has left; `None` when there is no live value that
    /// expires.
    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError>;

    /// Stores `value` under `key` for `ttl`, replacing any value.
    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError>;

    /// Removes `key` and returns its live value, atomically.
    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError>;

    /// Counts one failure of `counter` and locks `lock` when the count reaches `max_attempts`,
    /// atomically; answers whether the lock stands.
    ///
    /// While `lock` is live nothing is counted and the lock is left alone (it is never extended).
    /// The count lives `window` from its first failure. The failure that reaches `max_attempts`
    /// stores `lock` for `lock_ttl` and removes `counter`, so exactly one of any number of
    /// concurrent failures sets the lock and the count restarts from zero.
    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError>;

    /// Removes `key`; answers whether a live value was removed.
    async fn delete(&self, key: &str) -> Result<bool, KeyValueError>;

    /// Lifts `lock`, which [`Self::count_failure`] set; answers whether it stood. A store that keeps
    /// a copy of a lock elsewhere also withdraws a copy that is still on its way.
    async fn lift(&self, lock: &str) -> Result<bool, KeyValueError> {
        self.delete(lock).await
    }

    /// Removes every key of `keys` in one round trip; answers how many live values were removed.
    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError>;
}

#[cfg(test)]
mod tests;
