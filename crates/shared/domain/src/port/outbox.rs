//! Outbox port: the rows of the transactional outbox and the store that relays them.

use std::time::SystemTime;

use crate::port::messaging::{MessagePublisher, MessagingError};
use crate::value_object::uuid::Uuid;

/// One event to publish, as it is stored in the same transaction as the change that raised it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxMessage {
    /// The envelope id: the identity of the event on the wire.
    pub id: Uuid,
    /// Topic the message is published to.
    pub topic: String,
    /// Record key: the id of the user, so that one user's events stay in order.
    pub key: String,
    /// Wire name of the event type.
    pub event_type: String,
    /// The JSON value of the record.
    pub payload: String,
    /// When the event happened.
    pub occurred_at: SystemTime,
}

/// The outbox could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the outbox store failed")]
pub struct OutboxStoreError;

/// What one batch of the relay did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayReport {
    /// Messages published and marked as published.
    pub published: usize,
    /// The failure that stopped the batch: the rest of the rows stay pending, in order.
    pub failure: Option<MessagingError>,
}

/// The store that the relay and the replay read.
#[async_trait::async_trait]
pub trait OutboxStore: std::fmt::Debug + Send + Sync {
    /// Publishes up to `limit` pending messages in order through `publisher` and marks each one
    /// published once the broker acknowledged it. The first failure ends the batch.
    async fn relay_batch(
        &self,
        limit: u32,
        publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, OutboxStoreError>;

    /// Publishes again the already published messages that happened between `from` and `to`
    /// (both included), in order, and returns how many were published.
    async fn replay(
        &self,
        from: SystemTime,
        to: SystemTime,
        publisher: &dyn MessagePublisher,
    ) -> Result<u64, ReplayError>;
}

/// Why a replay stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    /// The outbox could not be read.
    #[error(transparent)]
    Store(#[from] OutboxStoreError),
    /// The broker did not take a message.
    #[error(transparent)]
    Publish(#[from] MessagingError),
}

#[cfg(test)]
mod tests;
