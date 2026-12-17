//! Key-value store double.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use shared_domain::Clock;

/// The store is unavailable: the failure of a double built with [`FakeKeyValueStore::failing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the key-value store is unavailable")
    }
}

impl std::error::Error for Unavailable {}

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
/// Valkey. Every operation answers [`Unavailable`] when the double was built with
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

    /// A store that answers [`Unavailable`] to every operation.
    #[must_use]
    pub fn failing(clock: Arc<dyn Clock>) -> Self {
        Self {
            failing: true,
            ..Self::new(clock)
        }
    }

    /// The live entries; the expired ones are removed first.
    fn live(&self) -> Result<MutexGuard<'_, HashMap<String, Entry>>, Unavailable> {
        if self.failing {
            return Err(Unavailable);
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

    /// Adds one to the counter of `key` and returns the new count. The first increment starts the
    /// window: the key expires `window` later, and later increments do not extend it.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn increment_with_window(&self, key: &str, window: Duration) -> Result<u64, Unavailable> {
        let expires_at = self.expiry(window);
        let mut entries = self.live()?;
        let entry = entries.entry(key.to_owned()).or_insert_with(|| Entry {
            value: String::from("0"),
            expires_at,
        });
        let count = entry.value.parse::<u64>().unwrap_or(0).saturating_add(1);
        entry.value = count.to_string();
        drop(entries);
        Ok(count)
    }

    /// Stores the text `value` (JSON, as the callers write it) under `key` for `ttl` unless the key is live;
    /// answers whether it stored.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, Unavailable> {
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
    /// [`Unavailable`] for a failing store.
    pub fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), Unavailable> {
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
    /// [`Unavailable`] for a failing store.
    pub fn get(&self, key: &str) -> Result<Option<String>, Unavailable> {
        Ok(self.live()?.get(key).map(|entry| entry.value.clone()))
    }

    /// Removes `key` and returns its live value.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn get_and_delete(&self, key: &str) -> Result<Option<String>, Unavailable> {
        Ok(self.live()?.remove(key).map(|entry| entry.value))
    }

    /// Removes `key`; answers whether a live value was removed.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn delete(&self, key: &str) -> Result<bool, Unavailable> {
        Ok(self.live()?.remove(key).is_some())
    }
}

#[cfg(test)]
mod tests;
