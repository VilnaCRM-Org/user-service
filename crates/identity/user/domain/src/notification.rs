//! The port that queues an account notification for notification-service.
//!
//! The record goes to the outbox, from where the relay publishes it to the `notifications` topic;
//! it never leaves the service before the broker acknowledged it.

use shared_domain::port::outbox::OutboxMessage;

/// The notification could not be queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the account notification could not be queued")]
pub struct NotificationQueueError;

/// Queues account notifications.
#[async_trait::async_trait]
pub trait NotificationQueue: std::fmt::Debug + Send + Sync {
    /// Appends `message` to the outbox. A message that is already there (same envelope id) is left
    /// as it is, so queueing twice queues once.
    ///
    /// # Errors
    ///
    /// [`NotificationQueueError`] when the outbox cannot be written.
    async fn queue(&self, message: OutboxMessage) -> Result<(), NotificationQueueError>;
}
