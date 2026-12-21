//! Object store double.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

pub use shared_domain::port::storage::StoredObject;
use shared_domain::port::storage::{ObjectStore, StorageError};

/// The store is unavailable: the failure of a double built with [`FakeObjectStore::failing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the object store is unavailable")
    }
}

impl std::error::Error for Unavailable {}

impl From<Unavailable> for StorageError {
    fn from(error: Unavailable) -> Self {
        Self(Box::new(error))
    }
}

/// An in-memory object store, keyed by the object key.
#[derive(Debug)]
pub struct FakeObjectStore {
    objects: Mutex<BTreeMap<String, StoredObject>>,
    failing: bool,
}

impl FakeObjectStore {
    /// An empty working store.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            objects: Mutex::new(BTreeMap::new()),
            failing: false,
        }
    }

    /// A store that answers [`Unavailable`] to every operation.
    #[must_use]
    pub const fn failing() -> Self {
        Self {
            objects: Mutex::new(BTreeMap::new()),
            failing: true,
        }
    }

    fn objects(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, BTreeMap<String, StoredObject>>, Unavailable> {
        if self.failing {
            return Err(Unavailable);
        }
        Ok(self.objects.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Stores an object under `key`, replacing any.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn put_now(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), Unavailable> {
        self.objects()?.insert(
            key.to_owned(),
            StoredObject {
                bytes,
                content_type: content_type.to_owned(),
            },
        );
        Ok(())
    }

    /// The object stored under `key`.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn get_now(&self, key: &str) -> Result<Option<StoredObject>, Unavailable> {
        Ok(self.objects()?.get(key).cloned())
    }

    /// Removes `key`; answers whether an object was removed.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn delete_now(&self, key: &str) -> Result<bool, Unavailable> {
        Ok(self.objects()?.remove(key).is_some())
    }

    /// The keys, in order.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing store.
    pub fn keys(&self) -> Result<Vec<String>, Unavailable> {
        Ok(self.objects()?.keys().cloned().collect())
    }
}

#[async_trait::async_trait]
impl ObjectStore for FakeObjectStore {
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StorageError> {
        Ok(self.put_now(key, bytes, content_type)?)
    }

    async fn get(&self, key: &str) -> Result<Option<StoredObject>, StorageError> {
        Ok(self.get_now(key)?)
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.delete_now(key)?;
        Ok(())
    }
}

impl Default for FakeObjectStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
