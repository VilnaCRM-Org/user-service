//! The lockout counters over the key-value store.
//!
//! The PHP service kept them in Valkey with one Lua script. This adapter keeps the same keys
//! (`signin_lockout_<sha256>` for the counter, `signin_lock_<sha256>` for the lock) and the same
//! rule over the atomic primitives of the key-value port, so the fake of the tests can stand in for
//! Valkey and a test can move the clock.
//!
//! Counting a failure is one atomic operation of the store (`count_failure`; a Lua script on
//! Valkey, as in PHP): it answers a live lock without counting, otherwise counts inside the window
//! and, at the limit, sets the lock once and restarts the count. However many failures race, the
//! count never passes the limit and the lock is set by exactly one of them.

use std::sync::Arc;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore};
use user_domain::credential::TokenHash as _;
use user_domain::lockout::{LockoutPolicy, LockoutStore, LockoutStoreError};

use crate::crypto::Sha256TokenHash;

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
        self.store
            .count_failure(
                &attempts_key(email),
                &lock_key(email),
                FailureLimits {
                    window: self.policy.attempt_window,
                    max_attempts: u64::from(self.policy.max_attempts),
                    lock_ttl: self.policy.lock_duration,
                },
            )
            .await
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
