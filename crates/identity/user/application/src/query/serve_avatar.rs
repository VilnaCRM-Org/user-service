//! Reads a stored avatar for the public route `GET /api/avatars/{key}`.
//!
//! Every upload has a new key that is never reused, so the bytes behind a key never change. With
//! the `s3` driver the avatar URL points at the CDN in front of the bucket, so this route would
//! only make the service proxy the bucket for anonymous callers: it answers "not found" there.

use std::sync::Arc;

use shared_domain::port::storage::{ObjectStore, StorageError};
use shared_domain::{Query, QueryHandler};
use user_domain::user::AvatarKey;

/// Reads the image stored under `key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeAvatar {
    /// The key from the path, already checked against the key pattern.
    pub key: AvatarKey,
}

/// The re-encoded WebP image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarImage(pub Vec<u8>);

impl Query for ServeAvatar {
    type Output = AvatarImage;
    type Error = ServeAvatarError;
    const NAME: &'static str = "ServeAvatar";
}

/// An avatar could not be served.
#[derive(Debug, thiserror::Error)]
pub enum ServeAvatarError {
    /// Nothing is stored under the key, or the driver does not serve avatars itself.
    #[error("avatar not found")]
    NotFound,
    /// The object store failed.
    #[error("the avatar storage is unavailable")]
    Unavailable(#[source] StorageError),
}

/// Handles [`ServeAvatar`].
#[derive(Debug, Clone)]
pub struct ServeAvatarHandler {
    store: Arc<dyn ObjectStore>,
    serves_itself: bool,
}

impl ServeAvatarHandler {
    /// The handler over `store`; `serves_itself` is true for the local driver and false for the
    /// `s3` driver, whose avatars a CDN serves.
    #[must_use]
    pub fn new(store: Arc<dyn ObjectStore>, serves_itself: bool) -> Self {
        Self {
            store,
            serves_itself,
        }
    }
}

#[async_trait::async_trait]
impl QueryHandler<ServeAvatar> for ServeAvatarHandler {
    async fn handle(&self, query: ServeAvatar) -> Result<AvatarImage, ServeAvatarError> {
        if !self.serves_itself {
            return Err(ServeAvatarError::NotFound);
        }
        self.store
            .get(query.key.as_str())
            .await
            .map_err(ServeAvatarError::Unavailable)?
            .map(|object| AvatarImage(object.bytes))
            .ok_or(ServeAvatarError::NotFound)
    }
}

#[cfg(test)]
mod tests;
