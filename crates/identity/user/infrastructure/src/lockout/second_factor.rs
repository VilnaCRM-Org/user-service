//! The second-factor lockout over the key-value store.
//!
//! One counter and one lock per account (`two_factor_failures_<sha256>` and
//! `two_factor_lock_<sha256>`, the digest of the account identifier), counted with the same atomic
//! operation as the sign-in lockout, and a marker (`two_factor_lock_notice_<sha256>`) that one
//! failure of any number that race for the lock wins, so that the owner is told once.

use std::sync::Arc;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore};
use user_domain::credential::TokenHash as _;
use user_domain::lockout::LockoutStoreError;
use user_domain::lockout::second_factor::{FailureOutcome, SecondFactorGuard, SecondFactorPolicy};

use crate::crypto::Sha256TokenHash;

/// Counts the wrong second-factor codes of an account in a key-value store.
#[derive(Debug, Clone)]
pub struct KeyValueSecondFactorGuard {
    store: Arc<dyn KeyValueStore>,
    policy: SecondFactorPolicy,
}

impl KeyValueSecondFactorGuard {
    /// The guard over `store` with the numbers of `policy`.
    #[must_use]
    pub fn new(store: Arc<dyn KeyValueStore>, policy: SecondFactorPolicy) -> Self {
        Self { store, policy }
    }

    async fn failed(&self, user_id: &str) -> Result<FailureOutcome, KeyValueError> {
        let locked = self
            .store
            .count_failure(
                &failures_key(user_id),
                &lock_key(user_id),
                FailureLimits {
                    window: self.policy.window,
                    max_attempts: u64::from(self.policy.max_failures),
                    lock_ttl: self.policy.window,
                },
            )
            .await?;
        if !locked {
            return Ok(FailureOutcome::Counted);
        }
        let fresh = self
            .store
            .set_if_absent(&notice_key(user_id), "1", self.policy.window)
            .await?;
        Ok(FailureOutcome::Locked { fresh })
    }
}

/// The store could not answer: the retry hint of the key-value store travels on.
const fn unavailable(error: KeyValueError) -> LockoutStoreError {
    let KeyValueError::Unavailable { retry_after } = error;
    LockoutStoreError { retry_after }
}

#[async_trait::async_trait]
impl SecondFactorGuard for KeyValueSecondFactorGuard {
    fn policy(&self) -> SecondFactorPolicy {
        self.policy
    }

    async fn is_locked(&self, user_id: &str) -> Result<bool, LockoutStoreError> {
        self.store
            .get(&lock_key(user_id))
            .await
            .map(|lock| lock.is_some())
            .map_err(unavailable)
    }

    async fn record_failure(&self, user_id: &str) -> Result<FailureOutcome, LockoutStoreError> {
        self.failed(user_id).await.map_err(unavailable)
    }

    async fn clear(&self, user_id: &str) -> Result<(), LockoutStoreError> {
        self.store
            .delete(&failures_key(user_id))
            .await
            .map(|_removed| ())
            .map_err(unavailable)
    }
}

fn digest(user_id: &str) -> String {
    Sha256TokenHash::new().digest(user_id)
}

/// The key of the counter of wrong codes: `two_factor_failures_<sha256>`.
#[must_use]
pub fn failures_key(user_id: &str) -> String {
    format!("two_factor_failures_{}", digest(user_id))
}

/// The key of the lock: `two_factor_lock_<sha256>`.
#[must_use]
pub fn lock_key(user_id: &str) -> String {
    format!("two_factor_lock_{}", digest(user_id))
}

/// The key of the marker of the notified lock: `two_factor_lock_notice_<sha256>`.
#[must_use]
pub fn notice_key(user_id: &str) -> String {
    format!("two_factor_lock_notice_{}", digest(user_id))
}

#[cfg(test)]
mod tests;
