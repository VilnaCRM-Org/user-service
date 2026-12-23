//! The lockout counters over the key-value store.
//!
//! The PHP service kept them in Valkey with one Lua script. This adapter keeps the same keys
//! (`signin_lockout_<sha256>` for the counter, `signin_lock_<sha256>` for the lock) for the count
//! of the whole account, and adds the keys of the count per client network
//! (`signin_net_lockout_<sha256>` and `signin_net_lock_<sha256>`, the digest of the address, the
//! network and the generation of the account). A password reset forgets every network at once by
//! moving the generation of the account (`signin_gen_<sha256>`), which the network keys carry, so
//! the old keys are never read again and expire by themselves. It works over the atomic primitives of the key-value port, so the fake of the tests
//! can stand in for Valkey and a test can move the clock.
//!
//! Counting a failure is two atomic operations of the store (`count_failure`; a Lua script on
//! Valkey, as in PHP), one per scope: each answers a live lock without counting, otherwise counts
//! inside the window and, at its limit, sets its lock once and restarts its count. However many
//! failures race, no count passes its limit and each lock is set by exactly one of them.

pub mod second_factor;

use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore};
use user_domain::credential::TokenHash as _;
use user_domain::lockout::{LockoutPolicy, LockoutStore, LockoutStoreError, client_network};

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

    async fn live(&self, key: &str) -> Result<bool, KeyValueError> {
        Ok(self.store.get(key).await?.is_some())
    }

    /// The generation of the account: empty until the first reset.
    async fn generation(&self, email: &str) -> Result<String, KeyValueError> {
        Ok(self
            .store
            .get(&generation_key(email))
            .await?
            .unwrap_or_default())
    }

    async fn locked(&self, email: &str, network: &str) -> Result<bool, KeyValueError> {
        let generation = self.generation(email).await?;
        Ok(self.live(&lock_key(email)).await?
            || self
                .live(&network_lock_key(email, network, &generation))
                .await?)
    }

    async fn remaining(&self, email: &str, network: &str) -> Result<Duration, KeyValueError> {
        let generation = self.generation(email).await?;
        let account = self.store.expires_in(&lock_key(email)).await?;
        let network = self
            .store
            .expires_in(&network_lock_key(email, network, &generation))
            .await?;
        Ok(account.max(network).unwrap_or_default())
    }

    async fn counted(
        &self,
        counter: &str,
        lock: &str,
        max_attempts: u32,
    ) -> Result<bool, KeyValueError> {
        self.store
            .count_failure(
                counter,
                lock,
                FailureLimits {
                    window: self.policy.attempt_window,
                    max_attempts: u64::from(max_attempts),
                    lock_ttl: self.policy.lock_duration,
                },
            )
            .await
    }

    async fn failed(&self, email: &str, network: &str) -> Result<bool, KeyValueError> {
        let generation = self.generation(email).await?;
        let network_locked = self
            .counted(
                &network_attempts_key(email, network, &generation),
                &network_lock_key(email, network, &generation),
                self.policy.max_attempts,
            )
            .await?;
        let account_locked = self
            .counted(
                &attempts_key(email),
                &lock_key(email),
                self.policy.account_max_attempts,
            )
            .await?;
        Ok(network_locked || account_locked)
    }

    async fn forgotten(&self, email: &str, network: &str) -> Result<(), KeyValueError> {
        let generation = self.generation(email).await?;
        self.store
            .delete(&network_attempts_key(email, network, &generation))
            .await?;
        Ok(())
    }

    /// Forgets the account counter and lock, and moves the generation, which hides every network
    /// counter and lock. The generation lives as long as the longest key it hides.
    async fn account_forgotten(&self, email: &str) -> Result<(), KeyValueError> {
        self.store.delete(&attempts_key(email)).await?;
        self.store.delete(&lock_key(email)).await?;
        let next = self
            .generation(email)
            .await?
            .parse::<u64>()
            .unwrap_or_default()
            .saturating_add(1);
        let ttl = self.policy.attempt_window.max(self.policy.lock_duration);
        self.store
            .set(&generation_key(email), &next.to_string(), ttl)
            .await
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

    async fn is_locked(
        &self,
        email: &str,
        client_address: &str,
    ) -> Result<bool, LockoutStoreError> {
        self.locked(email, &client_network(client_address))
            .await
            .map_err(unavailable)
    }

    async fn lock_remaining(
        &self,
        email: &str,
        client_address: &str,
    ) -> Result<Duration, LockoutStoreError> {
        self.remaining(email, &client_network(client_address))
            .await
            .map_err(unavailable)
    }

    async fn record_failure(
        &self,
        email: &str,
        client_address: &str,
    ) -> Result<bool, LockoutStoreError> {
        self.failed(email, &client_network(client_address))
            .await
            .map_err(unavailable)
    }

    async fn clear(&self, email: &str, client_address: &str) -> Result<(), LockoutStoreError> {
        self.forgotten(email, &client_network(client_address))
            .await
            .map_err(unavailable)
    }

    async fn clear_account(&self, email: &str) -> Result<(), LockoutStoreError> {
        self.account_forgotten(email).await.map_err(unavailable)
    }
}

/// The SHA-256 of `text`, which the keys carry.
fn digest(text: &str) -> String {
    Sha256TokenHash::new().digest(text)
}

/// The digest of the address, the network of a client and the generation of the account, which
/// the keys of a network carry.
fn network_digest(email: &str, network: &str, generation: &str) -> String {
    digest(&format!("{email}|{network}|{generation}"))
}

/// The key of the generation of the account, which a password reset moves:
/// `signin_gen_<sha256>`.
#[must_use]
pub fn generation_key(email: &str) -> String {
    format!("signin_gen_{}", digest(email))
}

/// The key of the failure counter of the whole account: `signin_lockout_<sha256>`.
#[must_use]
pub fn attempts_key(email: &str) -> String {
    format!("signin_lockout_{}", digest(email))
}

/// The key of the lock of the whole account: `signin_lock_<sha256>`.
#[must_use]
pub fn lock_key(email: &str) -> String {
    format!("signin_lock_{}", digest(email))
}

/// The key of the failure counter of the account for one client network: `signin_net_lockout_<sha256>`.
///
/// The network is as [`client_network`] names it and the generation as [`generation_key`] holds it,
/// empty before the first reset.
#[must_use]
pub fn network_attempts_key(email: &str, network: &str, generation: &str) -> String {
    format!(
        "signin_net_lockout_{}",
        network_digest(email, network, generation)
    )
}

/// The key of the lock of the account for one client network: `signin_net_lock_<sha256>`.
#[must_use]
pub fn network_lock_key(email: &str, network: &str, generation: &str) -> String {
    format!(
        "signin_net_lock_{}",
        network_digest(email, network, generation)
    )
}

#[cfg(test)]
mod tests;
