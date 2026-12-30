//! The lockouts and the social states with a standby.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use shared_domain::{Metrics, UuidGenerator as _};

use super::guard::{Refused, ValkeyGuard};
use super::standby::{Recorder, StandbyStore, StoreUse};
use crate::id::UuidV7Generator;

/// The start of the standby key that says a key of Valkey still has to be removed.
const REMOVE_LATER: &str = "remove_later:";

/// The start of the standby key of the process that is removing a key of Valkey now.
const REMOVING: &str = "removing:";

/// The start of the standby key that says a lock was lifted a moment ago; each lift has a value of its
/// own.
const LIFTED: &str = "lifted:";

/// How long the two notes above stay, beside the time of a call to Valkey: longer than the calls to
/// the database take.
const REMOVING_TTL: Duration = Duration::from_secs(30);

/// The start of the standby key that says a value was consumed.
const CONSUMED: &str = "consumed:";

/// Keeps the values in Valkey, and in the database when Valkey does not answer.
///
/// Another process, or this one a moment ago, may have written to the other store, so:
///
/// - **A lock holds until it expires, whichever store has it.** A read asks both stores, also while
///   Valkey answers. Of two values the longer or greater one counts: of a lock only its being there matters, and the
///   generation of an account only grows.
/// - **A lock of Valkey is copied to the database** by the failure that meets or sets it. Valkey
///   counts nothing while its lock stands, so without the copy one lost read would let a guess
///   through that neither store counts. A lock that is lifted leaves a short note before it leaves the
///   database, so a copy that was under way finds a note that was not there before, and is withdrawn.
///   Each copy has a value of its own, so what is withdrawn is never a newer lock.
/// - **A failure is counted in one store.** Each store keeps its count when the other takes over, so
///   any number of switches inside one window gives a guesser at most one more budget, beside the guess
///   that Valkey answers with its lock, which no store counts, and those in flight with it.
/// - **A removal reaches both stores.** One that Valkey missed is noted in the database and made
///   good before the key is next believed, so a password reset during an outage also lifts a lock that
///   Valkey still holds. While the removal is due, a failure is counted in the database: what Valkey
///   counted would be removed too.
/// - **A generation is written to both stores**, so that no switch brings back what it hides.
/// - **A state is consumed once.** A write that timed out can have left the value in both stores; the
///   first consumer leaves a mark in the database and only the one that sets it gets the value.
///
/// A key that is removed is written again by a count only, never by a plain write: a removal that is
/// still due would take the new value with it.
///
/// The database is asked for each of these also while Valkey answers, and a failure of it fails the
/// use: a sign-in reads its account there anyway.
#[derive(Debug, Clone)]
pub struct FallbackKeyValue {
    primary: Arc<dyn KeyValueStore>,
    standby: Arc<dyn StandbyStore>,
    recorder: Recorder,
    purpose: StoreUse,
    longest_value: Duration,
}

/// How far the removal of a key from Valkey is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    /// None was due.
    None,
    /// It was made good now.
    Done,
    /// Valkey still holds what should be gone.
    Due,
}

impl FallbackKeyValue {
    /// The values of `primary` behind `guard`, with `standby` in its place, used for `purpose`.
    ///
    /// `longest_value` is the longest time that a value lives; the notes about a value live as long.
    #[must_use]
    pub fn new(
        (primary, standby): (Arc<dyn KeyValueStore>, Arc<dyn StandbyStore>),
        guard: Arc<ValkeyGuard>,
        metrics: Arc<dyn Metrics>,
        purpose: StoreUse,
        longest_value: Duration,
    ) -> Self {
        Self {
            primary,
            standby,
            recorder: Recorder { guard, metrics },
            purpose,
            longest_value,
        }
    }

    /// Asks the standby: in place of Valkey when that gave no answer, beside it otherwise.
    async fn standby<T>(
        &self,
        valkey_answered: bool,
        call: impl Future<Output = Result<T, KeyValueError>> + Send,
    ) -> Result<T, KeyValueError> {
        if valkey_answered {
            self.recorder.beside(self.purpose, call).await
        } else {
            self.recorder.instead(self.purpose, call).await
        }
    }

    /// Removes `key` from Valkey when a removal is still due.
    ///
    /// The note stays until Valkey has answered, so a request that is dropped in between loses
    /// nothing. One process removes at a time and looks at the note again before it does: a second
    /// removal would take with it what was counted after the first.
    async fn catch_up(&self, key: &str) -> Result<Removal, KeyValueError> {
        let note = format!("{REMOVE_LATER}{key}");
        if self.beside(self.standby.get(&note)).await?.is_none() {
            return Ok(Removal::None);
        }
        let claim = format!("{REMOVING}{key}");
        let claimed = self.standby.set_if_absent(&claim, "1", self.removing_ttl());
        if !self.beside(claimed).await? {
            return Ok(Removal::Due);
        }
        let removal = self.remove_noted(key, &note).await;
        self.beside(self.standby.delete(&claim)).await?;
        removal
    }

    /// The claim and the note of a lifted lock outlast the calls to Valkey, whatever its timeouts are.
    fn removing_ttl(&self) -> Duration {
        REMOVING_TTL.saturating_add(self.recorder.guard.limit())
    }

    async fn remove_noted(&self, key: &str, note: &str) -> Result<Removal, KeyValueError> {
        if self.beside(self.standby.get(note)).await?.is_none() {
            return Ok(Removal::Done);
        }
        let deleted = self.recorder.guard.call(self.primary.delete(key)).await;
        if deleted.is_err() {
            return Ok(Removal::Due);
        }
        self.beside(self.standby.delete(note)).await?;
        Ok(Removal::Done)
    }

    /// Asks the standby for its part of a use that Valkey has as well.
    async fn beside<T>(
        &self,
        call: impl Future<Output = Result<T, KeyValueError>> + Send,
    ) -> Result<T, KeyValueError> {
        self.recorder.beside(self.purpose, call).await
    }

    /// Counts in Valkey, or in the standby when Valkey does not answer or one of `keys` is still to be
    /// removed there. The second value says whether Valkey did.
    async fn count<T>(
        &self,
        keys: &[&str],
        primary: impl Future<Output = Result<T, KeyValueError>> + Send,
        standby: impl Future<Output = Result<T, KeyValueError>> + Send,
    ) -> Result<(T, bool), KeyValueError> {
        let mut due = false;
        for key in keys {
            due |= self.catch_up(key).await? == Removal::Due;
        }
        if !due && let Ok(counted) = self.recorder.guard.call(primary).await {
            return Ok((counted, true));
        }
        let counted = self.recorder.instead(self.purpose, standby).await?;
        Ok((counted, false))
    }

    async fn note_removal(&self, key: &str) -> Result<(), KeyValueError> {
        let note = format!("{REMOVE_LATER}{key}");
        let noted = self.standby.set(&note, "1", self.longest_value);
        self.standby(true, noted).await
    }

    /// The greater of what the two stores hold for `key`.
    async fn greater<T: Ord + Send + Sync>(
        &self,
        key: &str,
        primary: impl Future<Output = Result<Option<T>, KeyValueError>> + Send,
        standby: impl Future<Output = Result<Option<T>, KeyValueError>> + Send,
    ) -> Result<Option<T>, KeyValueError> {
        let answer = self.recorder.guard.call(primary).await;
        let kept = self.standby(answer.is_ok(), standby).await?;
        match answer.unwrap_or_default() {
            Some(value) if self.catch_up(key).await? == Removal::None => Ok(kept.max(Some(value))),
            _ => Ok(kept),
        }
    }

    async fn consumed(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let primary = self.primary.get_and_delete(key);
        let answer = self.recorder.guard.call(primary).await;
        let standby = self.standby.get_and_delete(key);
        let kept = self.standby(answer.is_ok(), standby).await?;
        let Some(value) = answer.unwrap_or_default().or(kept) else {
            return Ok(None);
        };
        let mark = format!("{CONSUMED}{key}");
        let marked = self.standby.set_if_absent(&mark, "1", self.longest_value);
        let first = self.standby(true, marked).await?;
        Ok(first.then_some(value))
    }

    async fn write(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        let primary = self.primary.set(key, value, ttl);
        let answered = self.recorder.guard.call(primary).await.is_ok();
        if answered && self.purpose == StoreUse::SocialState {
            return Ok(());
        }
        self.standby(answered, self.standby.set(key, value, ttl))
            .await
    }

    /// Gives the database the lock that Valkey has, for the time that is left of it, or for the whole
    /// `ttl` when Valkey does not say. `before` is the note of the last lift from before the failure
    /// was counted.
    ///
    /// When the lock was lifted in the meantime the copy is withdrawn, and a newer lock that Valkey may
    /// have by now is copied instead: its own copy can have found this one in its place.
    async fn copy_lock(
        &self,
        lock: &str,
        ttl: Duration,
        before: Option<String>,
    ) -> Result<(), KeyValueError> {
        let left = self.left_in_valkey(lock).await.unwrap_or(Some(ttl));
        if !self.is_copy_withdrawn(lock, left, before).await? {
            return Ok(());
        }
        let before = self.last_lift(lock).await?;
        let due = format!("{REMOVE_LATER}{lock}");
        if self.beside(self.standby.get(&due)).await?.is_none() {
            let left = self.left_in_valkey(lock).await.unwrap_or_default();
            self.is_copy_withdrawn(lock, left, before).await?;
        }
        Ok(())
    }

    async fn left_in_valkey(&self, lock: &str) -> Result<Option<Duration>, Refused> {
        self.recorder
            .guard
            .call(self.primary.expires_in(lock))
            .await
    }

    /// Copies `lock` to the database for the time that is `left` of it, and withdraws this copy, and
    /// no newer lock, when the lock was lifted since `before` was read.
    async fn is_copy_withdrawn(
        &self,
        lock: &str,
        left: Option<Duration>,
        before: Option<String>,
    ) -> Result<bool, KeyValueError> {
        let Some(left) = left else {
            return Ok(false);
        };
        let own = UuidV7Generator.generate().to_string();
        let copy = self.standby.set_if_absent(lock, &own, left);
        if !self.beside(copy).await? {
            return Ok(false);
        }
        let now = self.last_lift(lock).await?;
        let lifted = now.is_some() && now != before;
        if lifted {
            self.beside(self.standby.delete_value(lock, &own)).await?;
        }
        Ok(lifted)
    }

    /// The note of the last lift of `lock`, while it stands.
    async fn last_lift(&self, lock: &str) -> Result<Option<String>, KeyValueError> {
        let note = format!("{LIFTED}{lock}");
        self.beside(self.standby.get(&note)).await
    }

    /// Lifts `lock` in both stores. The note comes after the removal from Valkey, so that a failure
    /// that is counted after the note meets no lock of before, and before the removal from the database, so that a
    /// copy that this removal does not meet meets the note.
    async fn lifted(&self, lock: &str) -> Result<bool, KeyValueError> {
        let answered = self.removed_from_valkey(&[lock.to_owned()]).await?;
        let note = format!("{LIFTED}{lock}");
        let own = UuidV7Generator.generate().to_string();
        self.beside(self.standby.set(&note, &own, self.removing_ttl()))
            .await?;
        let kept = self.standby(answered.is_some(), self.standby.delete(lock));
        Ok(kept.await? || answered.unwrap_or_default() > 0)
    }

    /// Removes `keys` from Valkey, or notes that they are still to be removed. The answer is how many
    /// Valkey removed, if it said so.
    async fn removed_from_valkey(&self, keys: &[String]) -> Result<Option<u64>, KeyValueError> {
        let answer = self
            .recorder
            .guard
            .call(self.primary.delete_many(keys))
            .await;
        if answer.is_err() {
            for key in keys {
                self.note_removal(key).await?;
            }
        }
        Ok(answer.ok())
    }

    async fn remove(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        let answer = self.removed_from_valkey(keys).await?;
        let removed = self.standby(answer.is_some(), self.standby.delete_many(keys));
        let removed = removed.await?;
        Ok(answer.unwrap_or_default().max(removed))
    }
}

/// A value that orders as the number it writes: the longer text is the greater one.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked(usize, String);

impl From<String> for Ranked {
    fn from(text: String) -> Self {
        Self(text.len(), text)
    }
}

#[async_trait::async_trait]
impl KeyValueStore for FallbackKeyValue {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        let (counted, _by_valkey) = self
            .count(
                &[key],
                self.primary.increment_with_window(key, window),
                self.standby.increment_with_window(key, window),
            )
            .await?;
        Ok(counted)
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        let primary = self.primary.set_if_absent(key, value, ttl);
        match self.recorder.guard.call(primary).await {
            Ok(stored) => Ok(stored),
            Err(_refused) => {
                let standby = self.standby.set_if_absent(key, value, ttl);
                self.recorder.instead(self.purpose, standby).await
            }
        }
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        let primary = async {
            self.primary
                .get(key)
                .await
                .map(|held| held.map(Ranked::from))
        };
        let standby = async {
            self.standby
                .get(key)
                .await
                .map(|held| held.map(Ranked::from))
        };
        let value = self.greater(key, primary, standby).await?;
        Ok(value.map(|Ranked(_length, text)| text))
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.greater(
            key,
            self.primary.expires_in(key),
            self.standby.expires_in(key),
        )
        .await
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        self.write(key, value, ttl).await
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.consumed(key).await
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        let before = self.last_lift(lock).await?;
        let (locked, by_valkey) = self
            .count(
                &[counter, lock],
                self.primary.count_failure(counter, lock, limits),
                self.standby.count_failure(counter, lock, limits),
            )
            .await?;
        if locked && by_valkey {
            self.copy_lock(lock, limits.lock_ttl, before).await?;
        }
        Ok(locked)
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        Ok(self.remove(&[key.to_owned()]).await? > 0)
    }

    async fn lift(&self, lock: &str) -> Result<bool, KeyValueError> {
        self.lifted(lock).await
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        self.remove(keys).await
    }
}

#[cfg(test)]
mod tests;
