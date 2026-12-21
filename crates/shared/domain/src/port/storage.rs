//! Object storage port.
//!
//! Where avatars live. The S3-compatible adapter (Cloudflare R2, `MinIO`) and the local filesystem
//! driver implement it.

/// An object: its bytes and its content type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    /// The content.
    pub bytes: Vec<u8>,
    /// The media type the object was stored with.
    pub content_type: String,
}

/// The object store failed; the application maps it to 503.
#[derive(Debug, thiserror::Error)]
#[error("the object store failed")]
pub struct StorageError(#[source] pub crate::error::BoxError);

impl StorageError {
    /// A failure described by `message`.
    #[must_use]
    pub fn new(message: &str) -> Self {
        Self(message.to_owned().into())
    }
}

/// A store of objects under text keys.
#[async_trait::async_trait]
pub trait ObjectStore: std::fmt::Debug + Send + Sync {
    /// Stores an object under `key`, replacing any.
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StorageError>;

    /// The object stored under `key`.
    async fn get(&self, key: &str) -> Result<Option<StoredObject>, StorageError>;

    /// Removes `key`; removing a missing object is not an error.
    async fn delete(&self, key: &str) -> Result<(), StorageError>;
}

#[cfg(test)]
mod tests;
