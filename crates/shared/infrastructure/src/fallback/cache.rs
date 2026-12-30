//! The read cache behind the breaker, without a standby.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use tokio::time::Instant;

use super::guard::{Refused, ValkeyGuard};

/// The `Retry-After` hint of a call that failed; a cache is open, so no client sees it.
const RETRY_AFTER: Duration = Duration::from_secs(1);

/// The read cache in Valkey: while the breaker is open every read is a miss and nothing waits.
///
/// Users are written while Valkey is away, and the entries of the cache that should have been
/// forgotten then are still there when it is back. After a removal that did not reach Valkey, every
/// read of this process is therefore a miss until the entries of that time have expired; the writes
/// of the misses replace them. Another process does not learn of it and can show the old entry for as
/// long, as after any removal that failed.
#[derive(Debug)]
pub struct GuardedCache {
    store: Arc<dyn KeyValueStore>,
    guard: Arc<ValkeyGuard>,
    longest_entry: Duration,
    stale_until: Mutex<Option<Instant>>,
}

impl GuardedCache {
    /// The cache `store` behind `guard`, whose entries live at most `longest_entry`.
    #[must_use]
    pub const fn new(
        store: Arc<dyn KeyValueStore>,
        guard: Arc<ValkeyGuard>,
        longest_entry: Duration,
    ) -> Self {
        Self {
            store,
            guard,
            longest_entry,
            stale_until: Mutex::new(None),
        }
    }

    fn is_stale(&self) -> bool {
        self.stale_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|until| Instant::now() < until)
    }

    fn missed_removal(&self) {
        *self
            .stale_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) =
            Instant::now().checked_add(self.longest_entry);
    }

    async fn read<T>(
        &self,
        call: impl Future<Output = Result<Option<T>, KeyValueError>> + Send,
    ) -> Result<Option<T>, KeyValueError> {
        if self.is_stale() {
            return Ok(None);
        }
        settled(self.guard.call_aside(call).await, None)
    }

    async fn remove<T>(
        &self,
        call: impl Future<Output = Result<T, KeyValueError>> + Send,
        nothing: T,
    ) -> Result<T, KeyValueError> {
        let removed = self.guard.call_aside(call).await;
        if removed.is_err() {
            self.missed_removal();
        }
        settled(removed, nothing)
    }
}

/// A call that the breaker held back did nothing, which is no failure of the cache: a line per
/// request would only repeat what the breaker has said once.
fn settled<T>(answer: Result<T, Refused>, nothing: T) -> Result<T, KeyValueError> {
    match answer {
        Ok(value) => Ok(value),
        Err(Refused::Skipped) => Ok(nothing),
        Err(Refused::Failed) => Err(KeyValueError::Unavailable {
            retry_after: RETRY_AFTER,
        }),
    }
}

/// The counters are no part of a cache: a cache that cannot count says so.
fn no_counter<T>(answer: Result<T, Refused>) -> Result<T, KeyValueError> {
    answer.or(Err(KeyValueError::Unavailable {
        retry_after: RETRY_AFTER,
    }))
}

#[async_trait::async_trait]
impl KeyValueStore for GuardedCache {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        no_counter(
            self.guard
                .call_aside(self.store.increment_with_window(key, window))
                .await,
        )
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        settled(
            self.guard
                .call_aside(self.store.set_if_absent(key, value, ttl))
                .await,
            false,
        )
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.read(self.store.get(key)).await
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.read(self.store.expires_in(key)).await
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        settled(
            self.guard.call_aside(self.store.set(key, value, ttl)).await,
            (),
        )
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.remove(self.store.get_and_delete(key), None).await
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        no_counter(
            self.guard
                .call_aside(self.store.count_failure(counter, lock, limits))
                .await,
        )
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        self.remove(self.store.delete(key), false).await
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        self.remove(self.store.delete_many(keys), 0).await
    }
}

#[cfg(test)]
mod tests;
