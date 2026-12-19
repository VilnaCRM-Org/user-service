//! Removes the avatar object of a deleted account.
//!
//! PHP deleted the object inside `DeleteUserCommandHandler`; here the deletion commits first and
//! this subscriber removes the object after `user.deleted`, through the same object store. Deleting
//! a missing object is not an error, so a redelivery is harmless.

use std::sync::Arc;

use serde_json::Value;
use shared_application::consumer::{ConsumedMessage, HandlerError, MessageHandler};
use shared_domain::port::storage::ObjectStore;
use user_domain::user::{AvatarKey, UserDeleted};

/// The name of the subscriber in the failure metric.
pub const SUBSCRIBER: &str = "avatar_cleanup";

/// Deletes the object named by `data.avatarKey` of `user.deleted`.
#[derive(Debug, Clone)]
pub struct AvatarCleanup {
    store: Arc<dyn ObjectStore>,
}

impl AvatarCleanup {
    /// The subscriber over `store`.
    #[must_use]
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self { store }
    }

    /// The event type this subscriber is registered for.
    #[must_use]
    pub const fn event_type() -> &'static str {
        UserDeleted::EVENT_TYPE
    }
}

#[async_trait::async_trait]
impl MessageHandler for AvatarCleanup {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        let Some(key) = message
            .envelope
            .pointer("/data/avatarKey")
            .and_then(Value::as_str)
        else {
            return Ok(());
        };
        // A key that is not one of the service's own is never handed to the store.
        let key = AvatarKey::parse(key).map_err(|_invalid| {
            HandlerError::Permanent("the avatar key is not valid".to_owned())
        })?;
        self.store
            .delete(key.as_str())
            .await
            .map_err(|_unavailable| {
                HandlerError::Transient("the avatar object could not be deleted".to_owned())
            })
    }
}

#[cfg(test)]
mod tests;
