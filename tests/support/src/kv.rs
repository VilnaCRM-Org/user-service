//! Key-value store double.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use shared_domain::Clock;
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};

/// The retry hint of the failure of a double built with [`FakeKeyValueStore::failing`].
pub const RETRY_AFTER: Duration = Duration::from_secs(1);

const UNAVAILABLE: KeyValueError = KeyValueError::Unavailable {
    retry_after: RETRY_AFTER,
};

/// Ten years: a longer ttl is cut to it, which no test can tell from for ever.
const LONGEST_TTL: Duration = Duration::from_hours(87_600);

#[derive(Debug)]
struct Entry {
    value: String,
    expires_at: SystemTime,
}

/// An in-memory key-value store whose keys expire by the clock it was given.
///
/// With the clock of a scenario, a step that advances the clock expires the keys, as time does for
/// Valkey. Every operation answers [`KeyValueError::Unavailable`] when the double was built with
/// [`FakeKeyValueStore::failing`].
#[derive(Debug)]
pub struct FakeKeyValueStore {
    clock: Arc<dyn Clock>,
    entries: Mutex<HashMap<String, Entry>>,
    failing: bool,
}

impl FakeKeyValueStore {
    /// A working store that reads the time from `clock`.
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            entries: Mutex::new(HashMap::new()),
            failing: false,
        }
    }

    /// A store that answers [`KeyValueError::Unavailable`] to every operation.
    #[must_use]
    pub fn failing(clock: Arc<dyn Clock>) -> Self {
        Self {
            failing: true,
            ..Self::new(clock)
        }
    }

    /// The live entries; the expired ones are removed first.
    fn live(&self) -> Result<MutexGuard<'_, HashMap<String, Entry>>, KeyValueError> {
        if self.failing {
            return Err(UNAVAILABLE);
        }
        let now = self.clock.now();
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|_key, entry| entry.expires_at > now);
        Ok(entries)
    }

    fn expiry(&self, ttl: Duration) -> SystemTime {
        let now = self.clock.now();
        now.checked_add(ttl.min(LONGEST_TTL)).unwrap_or(now)
    }

    /// Adds one to the counter of `key` and returns the new count and the time the window has left. The first increment starts the
    /// window: the key expires `window` later, and later increments do not extend it.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn increment_with_window_now(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        let expires_at = self.expiry(window);
        let now = self.clock.now();
        let mut entries = self.live()?;
        let entry = entries.entry(key.to_owned()).or_insert_with(|| Entry {
            value: String::from("0"),
            expires_at,
        });
        let count = entry.value.parse::<u64>().unwrap_or(0).saturating_add(1);
        entry.value = count.to_string();
        let expires_in = entry.expires_at.duration_since(now).unwrap_or_default();
        drop(entries);
        Ok(Window { count, expires_in })
    }

    /// Stores the text `value` (JSON, as the callers write it) under `key` for `ttl` unless the key is live;
    /// answers whether it stored.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn set_if_absent_now(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        let expires_at = self.expiry(ttl);
        let mut entries = self.live()?;
        if entries.contains_key(key) {
            return Ok(false);
        }
        entries.insert(
            key.to_owned(),
            Entry {
                value: value.to_owned(),
                expires_at,
            },
        );
        drop(entries);
        Ok(true)
    }

    /// Stores `value` under `key` for `ttl`, replacing any value.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn set_now(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        let expires_at = self.expiry(ttl);
        self.live()?.insert(
            key.to_owned(),
            Entry {
                value: value.to_owned(),
                expires_at,
            },
        );
        Ok(())
    }

    /// The live value of `key`.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn get_now(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        Ok(self.live()?.get(key).map(|entry| entry.value.clone()))
    }

    /// The time the live value of `key` has left.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn expires_in_now(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        let now = self.clock.now();
        Ok(self
            .live()?
            .get(key)
            .map(|entry| entry.expires_at.duration_since(now).unwrap_or_default()))
    }

    /// Removes `key` and returns its live value.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn get_and_delete_now(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        Ok(self.live()?.remove(key).map(|entry| entry.value))
    }

    /// Counts one failure of `counter` and locks `lock` at the limit, as the script of Valkey does;
    /// answers whether the lock stands.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn count_failure_now(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        let window_ends = self.expiry(limits.window);
        let lock_ends = self.expiry(limits.lock_ttl);
        let mut entries = self.live()?;
        if entries.contains_key(lock) {
            return Ok(true);
        }
        let entry = entries.entry(counter.to_owned()).or_insert_with(|| Entry {
            value: String::from("0"),
            expires_at: window_ends,
        });
        let count = entry.value.parse::<u64>().unwrap_or(0).saturating_add(1);
        entry.value = count.to_string();
        if count < limits.max_attempts {
            return Ok(false);
        }
        entries.remove(counter);
        entries.insert(
            lock.to_owned(),
            Entry {
                value: String::from("1"),
                expires_at: lock_ends,
            },
        );
        drop(entries);
        Ok(true)
    }

    /// Removes `key`; answers whether a live value was removed.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn delete_now(&self, key: &str) -> Result<bool, KeyValueError> {
        Ok(self.live()?.remove(key).is_some())
    }

    /// Removes every key of `keys`; answers how many live values were removed.
    ///
    /// # Errors
    ///
    /// [`KeyValueError::Unavailable`] for a failing store.
    pub fn delete_many_now(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        let mut entries = self.live()?;
        let removed = keys
            .iter()
            .filter(|key| entries.remove(key.as_str()).is_some())
            .count();
        drop(entries);
        Ok(u64::try_from(removed).unwrap_or(u64::MAX))
    }
}

#[async_trait::async_trait]
impl KeyValueStore for FakeKeyValueStore {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        self.increment_with_window_now(key, window)
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        self.set_if_absent_now(key, value, ttl)
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.get_now(key)
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.expires_in_now(key)
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        self.set_now(key, value, ttl)
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.get_and_delete_now(key)
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        self.count_failure_now(counter, lock, limits)
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        self.delete_now(key)
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        self.delete_many_now(keys)
    }
}

#[cfg(test)]
mod tests;
