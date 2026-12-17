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

    /// Stores `value` under `key` for `ttl`, replacing any value.
    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError>;

    /// Removes `key` and returns its live value, atomically.
    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError>;

    /// Removes `key`; answers whether a live value was removed.
    async fn delete(&self, key: &str) -> Result<bool, KeyValueError>;
}

#[cfg(test)]
mod tests;
