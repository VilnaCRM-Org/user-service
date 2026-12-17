//! The lockout counters over the key-value store.
//!
//! The PHP service kept them in Valkey with one Lua script. This adapter keeps the same keys
//! (`signin_lockout_<sha256>` for the counter, `signin_lock_<sha256>` for the lock) and the same
//! rule over the atomic primitives of the key-value port, so the fake of the tests can stand in for
//! Valkey and a test can move the clock.
//!
//! The counter is an atomic increment inside a window, and the lock is set with "only if absent",
//! so the lock is set once and never extended. The one difference from the script is that a failure
//! that read "no lock" just before another request set the lock may count once more after the
//! counter was reset; the lock still stands, so the extra count only matters when the lock ends and
//! it is at most the number of requests that raced the locking attempt.

use std::sync::Arc;

use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use user_domain::credential::TokenHash as _;
use user_domain::lockout::{LockoutPolicy, LockoutStore, LockoutStoreError};

use crate::crypto::Sha256TokenHash;

/// The value stored under the lock key.
const LOCKED: &str = "1";

/// Counts the failed sign-ins of an account in a key-value store.
#[derive(Debug, Clone)]
pub struct KeyValueLockoutStore {
    store: Arc<dyn KeyValueStore>,
    policy: LockoutPolicy,
}

impl KeyValueLockoutStore {
    /// The lockout over `store` with the numbers of `policy`.
    #[must_use]
    pub fn new(store: Arc<dyn KeyValueStore>, policy: LockoutPolicy) -> Self {
        Self { store, policy }
    }

    async fn locked(&self, email: &str) -> Result<bool, KeyValueError> {
        Ok(self.store.get(&lock_key(email)).await?.is_some())
    }

    async fn failed(&self, email: &str) -> Result<bool, KeyValueError> {
        if self.locked(email).await? {
            return Ok(true);
        }
        let attempts = attempts_key(email);
        let window = self
            .store
            .increment_with_window(&attempts, self.policy.attempt_window)
            .await?;
        if window.count < u64::from(self.policy.max_attempts) {
            return Ok(false);
        }
        self.store
            .set_if_absent(&lock_key(email), LOCKED, self.policy.lock_duration)
            .await?;
        self.store.delete(&attempts).await?;
        Ok(true)
    }

    async fn forgotten(&self, email: &str) -> Result<(), KeyValueError> {
        self.store.delete(&attempts_key(email)).await?;
        self.store.delete(&lock_key(email)).await?;
        Ok(())
    }
}

/// The store could not answer: the retry hint of the key-value store travels on.
const fn unavailable(error: KeyValueError) -> LockoutStoreError {
    let KeyValueError::Unavailable { retry_after } = error;
    LockoutStoreError { retry_after }
}

#[async_trait::async_trait]
impl LockoutStore for KeyValueLockoutStore {
    fn policy(&self) -> LockoutPolicy {
        self.policy
    }

    async fn is_locked(&self, email: &str) -> Result<bool, LockoutStoreError> {
        self.locked(email).await.map_err(unavailable)
    }

    async fn record_failure(&self, email: &str) -> Result<bool, LockoutStoreError> {
        self.failed(email).await.map_err(unavailable)
    }

    async fn clear(&self, email: &str) -> Result<(), LockoutStoreError> {
        self.forgotten(email).await.map_err(unavailable)
    }
}

/// The SHA-256 of the normalised address, which both keys carry.
fn digest(email: &str) -> String {
    Sha256TokenHash::new().digest(email)
}

/// The key of the failure counter: `signin_lockout_<sha256>`.
#[must_use]
pub fn attempts_key(email: &str) -> String {
    format!("signin_lockout_{}", digest(email))
}

/// The key of the lock: `signin_lock_<sha256>`.
#[must_use]
pub fn lock_key(email: &str) -> String {
    format!("signin_lock_{}", digest(email))
}

#[cfg(test)]
mod tests;
