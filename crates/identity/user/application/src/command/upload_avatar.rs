//! Uploads or replaces the avatar of a user, with the access rules and the order of the PHP
//! `UserAvatarUploadProcessor` and `UploadUserAvatarCommandHandler`.
//!
//! The record is read first (404), then the owner is checked (403), then the upload is judged
//! (422), then the image is re-encoded, stored under a new key and the user is saved. The previous
//! object is removed after the save, and a failure of that removal is only logged: the database
//! change is committed and the object is unreachable, as in the PHP `FailSafeAvatarStorage`.

use shared_domain::AuditLog;
use std::sync::Arc;

use shared_domain::port::storage::{ObjectStore, StorageError};
use shared_domain::{Command, CommandHandler, UuidGenerator};
use tokio::sync::Semaphore;
use user_domain::access_token::Principal;
use user_domain::avatar::{AvatarError, AvatarProcessingError, AvatarProcessor, generate_key};
use user_domain::user::{AvatarKey, User, UserColumn, UserRepository, UserRepositoryError};

use crate::audit;
use crate::query::get_user::access::{owns, user_role};
use crate::session_guard::SessionGuard;
use user_domain::session::SessionStoreError;

/// The content type every stored avatar has.
pub const CONTENT_TYPE: &str = "image/webp";

/// Stores the avatar `upload` for the user `id`, on behalf of `caller`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadAvatar {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
    /// The bytes of the file part, or why the request has none; it is judged after the access
    /// rules, as the PHP processor does.
    pub upload: Result<Vec<u8>, AvatarError>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl Command for UploadAvatar {
    type Error = UploadAvatarError;
    const NAME: &'static str = "UploadAvatar";
}

/// An avatar could not be stored.
#[derive(Debug, thiserror::Error)]
pub enum UploadAvatarError {
    /// No user has the identifier.
    #[error("user not found")]
    NotFound,
    /// The session of the caller ended while the request was on its way.
    #[error("authentication required")]
    Unauthenticated,
    /// The session store could not answer.
    #[error("the session store is unavailable")]
    Sessions(#[source] SessionStoreError),
    /// The caller is anonymous, lacks the role or is not the owner.
    #[error("access denied")]
    Forbidden,
    /// The upload breaks a rule of the avatar; the client is at fault.
    #[error(transparent)]
    Invalid(AvatarError),
    /// The image could not be encoded, or the worker that encodes it died.
    #[error("the image could not be encoded")]
    EncodingFailed,
    /// The object store failed.
    #[error("the avatar could not be stored")]
    Storage(#[source] StorageError),
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
}

/// What the handler needs.
#[derive(Debug, Clone)]
pub struct UploadAvatarPorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// Finds and saves the user.
    pub users: Arc<dyn UserRepository>,
    /// Re-encodes the upload.
    pub processor: Arc<dyn AvatarProcessor>,
    /// Keeps the images.
    pub store: Arc<dyn ObjectStore>,
    /// The session of the caller.
    pub session: SessionGuard,
    /// Generates the keys.
    pub ids: Arc<dyn UuidGenerator>,
    /// Bounds the uploads that decode at once, each of which holds a decoded image (up to 16
    /// megapixels of RGBA) in memory: a permit is held while an upload is decoded and the rest
    /// wait. The composition root sizes it to the parallelism of the machine.
    pub decodes: Arc<Semaphore>,
}

/// Handles [`UploadAvatar`].
#[derive(Debug, Clone)]
pub struct UploadAvatarHandler {
    ports: UploadAvatarPorts,
}

impl UploadAvatarHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: UploadAvatarPorts) -> Self {
        Self { ports }
    }

    /// Re-encodes `contents` off the async executor, once a permit of the decodes is free.
    ///
    /// The permit moves into the blocking task, so it is held for as long as the image is in
    /// memory even when the request is dropped while the task still runs.
    async fn normalise(&self, contents: Vec<u8>) -> Result<Vec<u8>, UploadAvatarError> {
        let permit = Arc::clone(&self.ports.decodes)
            .acquire_owned()
            .await
            .map_err(|_closed| UploadAvatarError::EncodingFailed)?;
        let processor = Arc::clone(&self.ports.processor);
        tokio::task::spawn_blocking(move || {
            let processed = processor.process(&contents);
            drop(permit);
            processed
        })
        .await
        .map_err(|_died| UploadAvatarError::EncodingFailed)?
        .map_err(|error| match error {
            AvatarProcessingError::Invalid(invalid) => UploadAvatarError::Invalid(invalid),
            AvatarProcessingError::EncodingFailed => UploadAvatarError::EncodingFailed,
        })
    }

    /// The record of the request, once the caller is its owner and still signed in.
    async fn owned(&self, command: &UploadAvatar) -> Result<User, UploadAvatarError> {
        let caller = command.caller.as_ref();
        user_role(caller).ok_or(UploadAvatarError::Forbidden)?;
        let user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await
            .map_err(UploadAvatarError::Users)?
            .ok_or(UploadAvatarError::NotFound)?;
        if !owns(caller, &user) {
            return Err(UploadAvatarError::Forbidden);
        }
        // An anonymous caller was refused above, by the role.
        if let Some(caller) = caller
            && !self
                .ports
                .session
                .holds(caller)
                .await
                .map_err(UploadAvatarError::Sessions)?
        {
            return Err(UploadAvatarError::Unauthenticated);
        }
        Ok(user)
    }

    async fn upload(&self, command: UploadAvatar) -> Result<(), UploadAvatarError> {
        let mut user = self.owned(&command).await?;
        let contents = command.upload.map_err(UploadAvatarError::Invalid)?;
        let image = self.normalise(contents).await?;
        let key = generate_key(self.ports.ids.as_ref());
        self.ports
            .store
            .put(key.as_str(), image, CONTENT_TYPE)
            .await
            .map_err(UploadAvatarError::Storage)?;
        let previous = user.set_avatar(Some(key.clone()));
        if let Err(error) = self
            .ports
            .users
            .update_column(&user, UserColumn::AvatarKey)
            .await
        {
            forget(self.ports.store.as_ref(), &key).await;
            return Err(UploadAvatarError::Users(error));
        }
        if let Some(previous) = previous {
            forget(self.ports.store.as_ref(), &previous).await;
        }
        Ok(())
    }
}

/// Removes the object of `key`; a failure is logged, because the object is unreachable and the
/// change that made it so is already committed.
pub(crate) async fn forget(store: &dyn ObjectStore, key: &AvatarKey) {
    if let Err(error) = store.delete(key.as_str()).await {
        orphaned(key, &error);
    }
}

fn orphaned(key: &AvatarKey, error: &StorageError) {
    let (operation, avatar_key) = ("avatar.cleanup", key.as_str());
    tracing::warn!(operation, avatar_key, %error, "Orphaned avatar object could not be deleted");
}

#[async_trait::async_trait]
impl CommandHandler<UploadAvatar> for UploadAvatarHandler {
    async fn handle(&self, command: UploadAvatar) -> Result<(), UploadAvatarError> {
        let caller = command.caller.clone();
        let client_address = command.client_address.clone();
        self.upload(command).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.as_ref().map(Principal::subject),
                caller.as_ref().and_then(Principal::session_id),
                &client_address,
                error.refusal(),
            );
        })
    }
}

impl UploadAvatarError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::Unauthenticated => Some("unauthenticated"),
            Self::NotFound
            | Self::Sessions(..)
            | Self::Invalid(..)
            | Self::EncodingFailed
            | Self::Storage(..)
            | Self::Users(..) => None,
        }
    }
}

#[cfg(test)]
mod tests;
