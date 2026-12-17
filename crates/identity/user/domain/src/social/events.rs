//! The port that stores the events of a social identity change.

use shared_domain::port::outbox::OutboxMessage;

/// The event could not be built or stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the social identity event could not be stored")]
pub struct EventsFailed;

/// Appends an event to the outbox, from where the relay publishes it.
#[async_trait::async_trait]
pub trait SocialEventSink: std::fmt::Debug + Send + Sync {
    /// Stores `message` for the relay.
    ///
    /// # Errors
    ///
    /// [`EventsFailed`] when the outbox cannot be written.
    async fn append(&self, message: OutboxMessage) -> Result<(), EventsFailed>;
}
