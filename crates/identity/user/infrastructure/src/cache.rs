//! The read cache of the user repository.
//!
//! [`CachedUserRepository`] wraps the store of the users: every read goes to it, and a write or a
//! delete forgets the keys of the user, including the key of the address it had before. Only
//! [`CachedUserReads`], which [`CachedUserRepository::reading`] builds, answers `find_by_id` and
//! `find_by_email` from Valkey, and the entry that it keeps holds no credential material (see
//! [`entry`]): its users are for display and existence checks, never for a decision about a
//! password, a code or a save. The cache is open: when Valkey fails the lookup falls through to the
//! wrapped repository and a warning is logged.

pub mod entry;
pub mod keys;

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Uuid;
use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use user_domain::user::{
    SavedUser, User, UserColumn, UserRepository, UserRepositoryError, normalize_email,
};

use entry::CachedUser;
use keys::{BY_EMAIL_TTL, BY_ID_TTL, email_key, id_key};

/// The key family that the warnings name.
const FAMILY: &str = "user";

/// A user repository that forgets the cached keys of the user it writes. Its reads always reach the
/// wrapped repository, so that a credential is never judged on a cached copy.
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

    /// The cached reads over `inner`, which must be the store that this repository writes through.
    #[must_use]
    pub fn reading(&self, inner: Arc<dyn UserRepository>) -> CachedUserReads {
        CachedUserReads {
            inner,
            store: Arc::clone(&self.store),
        }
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
            open(removed, false);
        }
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

/// The reads of the users that the cache answers; the users it returns carry no credential and are
/// never saved, so a save through it is refused.
#[derive(Debug, Clone)]
pub struct CachedUserReads {
    inner: Arc<dyn UserRepository>,
    store: Arc<dyn KeyValueStore>,
}

impl CachedUserReads {
    /// The user cached under `key`; an entry that cannot be read is removed and is a miss.
    async fn cached(&self, key: &str) -> Option<User> {
        let text = open(self.store.get(key).await, None)?;
        let user = CachedUser::decode(&text);
        if user.is_none() {
            self.discard_unreadable(key).await;
        }
        user
    }

    async fn discard_unreadable(&self, key: &str) {
        warn_unreadable(key);
        open(self.store.delete(key).await, false);
    }

    /// Stores `user` under `key` for `ttl`; a failure is logged.
    async fn remember(&self, key: &str, user: &User, ttl: std::time::Duration) {
        let text = CachedUser::encode(user);
        open(self.store.set(key, &text, ttl).await, ());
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
            open(self.store.delete(&key).await, false);
        }
        let found = self.inner.find_by_email(email).await?;
        if let Some(user) = &found {
            self.remember(&key, user, BY_EMAIL_TTL).await;
        }
        Ok(found)
    }
}

/// Settles the answer of the cache: a failure is a miss and a warning.
fn open<T>(result: Result<T, KeyValueError>, miss: T) -> T {
    result.unwrap_or_else(|error| {
        warn_miss(&error);
        miss
    })
}

fn warn_miss(error: &KeyValueError) {
    tracing::warn!(key_family = FAMILY, %error, "key-value store down, treated as a miss");
}

fn warn_unreadable(key: &str) {
    tracing::warn!(key_family = FAMILY, key, "unreadable cache entry removed");
}

#[async_trait]
impl UserRepository for CachedUserRepository {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        self.write(user).await
    }

    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        self.inner.update_column(user, column).await?;
        self.forget(user, None).await;
        Ok(())
    }

    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.remove(user).await
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.inner.find_by_id(id).await
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.inner.find_by_email(email).await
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

#[async_trait]
impl UserRepository for CachedUserReads {
    async fn save(&self, _user: &User) -> Result<SavedUser, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn update_column(
        &self,
        _user: &User,
        _column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }

    async fn delete(&self, _user: &User) -> Result<(), UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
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
