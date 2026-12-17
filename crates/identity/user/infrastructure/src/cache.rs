//! The read cache of the user repository.
//!
//! [`CachedUserRepository`] wraps another repository and answers `find_by_id` and `find_by_email`
//! from Valkey. A key holds the JSON form of the stored user; a write or a delete forgets the keys of
//! the user, including the key of the address it had before. The cache is open: when Valkey fails the
//! lookup falls through to the wrapped repository and a warning is logged.

pub mod entry;
pub mod keys;

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Uuid;
use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use user_domain::user::{SavedUser, User, UserRepository, UserRepositoryError, normalize_email};

use entry::CachedUser;
use keys::{BY_EMAIL_TTL, BY_ID_TTL, email_key, id_key};

/// The key family that the warnings name.
const FAMILY: &str = "user";

/// A user repository with a read cache in front of it.
#[derive(Debug, Clone)]
pub struct CachedUserRepository {
    inner: Arc<dyn UserRepository>,
    store: Arc<dyn KeyValueStore>,
}

impl CachedUserRepository {
    /// The repository `inner` behind the cache `store`.
    #[must_use]
    pub fn new(inner: Arc<dyn UserRepository>, store: Arc<dyn KeyValueStore>) -> Self {
        Self { inner, store }
    }

    /// Forgets the keys of a user whose row changed or was removed: its id, its address and, for a
    /// change, the address it had before. A failure is logged and never reaches the caller.
    pub async fn forget(&self, user: &User, previous_email: Option<&str>) {
        let mut keys = vec![id_key(user.id()), email_key(user.email())];
        if let Some(previous) = previous_email {
            keys.push(email_key(previous));
        }
        keys.sort();
        keys.dedup();
        for key in keys {
            let removed = self.store.delete(&key).await;
            Self::open(removed, false);
        }
    }

    /// Settles the answer of the cache: a failure is a miss and a warning.
    fn open<T>(result: Result<T, KeyValueError>, miss: T) -> T {
        result.unwrap_or_else(|error| {
            warn_miss(&error);
            miss
        })
    }

    /// The user cached under `key`; an entry that cannot be read is removed and is a miss.
    async fn cached(&self, key: &str) -> Option<User> {
        let text = Self::open(self.store.get(key).await, None)?;
        let user = CachedUser::decode(&text);
        if user.is_none() {
            self.discard_unreadable(key).await;
        }
        user
    }

    async fn discard_unreadable(&self, key: &str) {
        warn_unreadable(key);
        Self::open(self.store.delete(key).await, false);
    }

    /// Stores `user` under `key` for `ttl`; a failure is logged.
    async fn remember(&self, key: &str, user: &User, ttl: std::time::Duration) {
        if let Some(text) = CachedUser::encode(user) {
            Self::open(self.store.set(key, &text, ttl).await, ());
        }
    }

    async fn id_lookup(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        let Ok(parsed) = Uuid::parse(id) else {
            return Ok(None);
        };
        let key = id_key(parsed);
        if let Some(user) = self.cached(&key).await {
            return Ok(Some(user));
        }
        let found = self.inner.find_by_id(id).await?;
        if let Some(user) = &found {
            self.remember(&key, user, BY_ID_TTL).await;
        }
        Ok(found)
    }

    async fn email_lookup(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        let key = email_key(email);
        if let Some(user) = self.cached(&key).await {
            if normalize_email(user.email()) == normalize_email(email) {
                return Ok(Some(user));
            }
            Self::open(self.store.delete(&key).await, false);
        }
        let found = self.inner.find_by_email(email).await?;
        if let Some(user) = &found {
            self.remember(&key, user, BY_EMAIL_TTL).await;
        }
        Ok(found)
    }

    async fn write(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        let saved = self.inner.save(user).await?;
        self.forget(user, saved.previous_email.as_deref()).await;
        Ok(saved)
    }

    async fn remove(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.inner.delete(user).await?;
        self.forget(user, None).await;
        Ok(())
    }
}

fn warn_miss(error: &KeyValueError) {
    tracing::warn!(
        key_family = FAMILY,
        %error,
        "key-value store unavailable, treated as a miss"
    );
}

fn warn_unreadable(key: &str) {
    tracing::warn!(key_family = FAMILY, key, "unreadable cache entry removed");
}

#[async_trait]
impl UserRepository for CachedUserRepository {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        self.write(user).await
    }

    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.remove(user).await
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.id_lookup(id).await
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.email_lookup(email).await
    }

    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.inner.find_by_email_case_insensitive(email).await
    }

    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.inner.find_by_emails(emails).await
    }
}

#[cfg(test)]
mod tests;
