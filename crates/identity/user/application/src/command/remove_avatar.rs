//! Removes the avatar of a user, with the access rules and the order of the PHP
//! `UserAvatarRemoveProcessor` and `RemoveUserAvatarCommandHandler`.
//!
//! A user without an avatar is left as it is, so removing twice is a no-op. The object is deleted
//! after the save; a failed delete is only logged.

use std::sync::Arc;

use shared_domain::port::storage::ObjectStore;
use shared_domain::{Command, CommandHandler};
use user_domain::access_token::Principal;
use user_domain::user::{UserColumn, UserRepository, UserRepositoryError};

use crate::command::upload_avatar::forget;
use crate::query::get_user::access::{owns, user_role};
use crate::session_guard::SessionGuard;
use user_domain::session::SessionStoreError;

/// Removes the avatar of the user `id`, on behalf of `caller`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveAvatar {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
}

impl Command for RemoveAvatar {
    type Error = RemoveAvatarError;
    const NAME: &'static str = "RemoveAvatar";
}

/// An avatar could not be removed.
#[derive(Debug, thiserror::Error)]
pub enum RemoveAvatarError {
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
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
}

/// What the handler needs.
#[derive(Debug, Clone)]
pub struct RemoveAvatarPorts {
    /// Finds and saves the user.
    pub users: Arc<dyn UserRepository>,
    /// Keeps the images.
    pub store: Arc<dyn ObjectStore>,
    /// The session of the caller.
    pub session: SessionGuard,
}

/// Handles [`RemoveAvatar`].
#[derive(Debug, Clone)]
pub struct RemoveAvatarHandler {
    ports: RemoveAvatarPorts,
}

impl RemoveAvatarHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: RemoveAvatarPorts) -> Self {
        Self { ports }
    }

    async fn remove(&self, command: RemoveAvatar) -> Result<(), RemoveAvatarError> {
        let caller = command.caller.as_ref();
        user_role(caller).ok_or(RemoveAvatarError::Forbidden)?;
        let mut user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await
            .map_err(RemoveAvatarError::Users)?
            .ok_or(RemoveAvatarError::NotFound)?;
        if !owns(caller, &user) {
            return Err(RemoveAvatarError::Forbidden);
        }
        let signed_in = match caller {
            Some(caller) => self
                .ports
                .session
                .holds(caller)
                .await
                .map_err(RemoveAvatarError::Sessions)?,
            None => false,
        };
        if !signed_in {
            return Err(RemoveAvatarError::Unauthenticated);
        }
        let Some(previous) = user.set_avatar(None) else {
            return Ok(());
        };
        self.ports
            .users
            .update_column(&user, UserColumn::AvatarKey)
            .await
            .map_err(RemoveAvatarError::Users)?;
        forget(self.ports.store.as_ref(), &previous).await;
        Ok(())
    }
}

#[async_trait::async_trait]
impl CommandHandler<RemoveAvatar> for RemoveAvatarHandler {
    async fn handle(&self, command: RemoveAvatar) -> Result<(), RemoveAvatarError> {
        self.remove(command).await
    }
}

#[cfg(test)]
mod tests;
