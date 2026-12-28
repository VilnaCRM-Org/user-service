//! Consumption ports: the records a worker reads, the log of the messages it applied and the
//! offsets it commits.

use std::time::{Duration, SystemTime};

use crate::port::messaging::MessagingError;
use crate::value_object::uuid::Uuid;

/// A record read from a topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingRecord {
    /// Topic the record was read from.
    pub topic: String,
    /// Partition of the topic.
    pub partition: i32,
    /// Offset of the record in its partition.
    pub offset: i64,
    /// Partitioning key.
    pub key: Option<String>,
    /// The value of the record.
    pub payload: Vec<u8>,
    /// Headers, in order.
    pub headers: Vec<(String, Vec<u8>)>,
    /// When the record was written to its topic, when the broker says.
    pub published_at: Option<SystemTime>,
}

impl IncomingRecord {
    /// The value of the first header called `name`.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&[u8]> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_slice())
    }

    /// The value of the first header called `name`, when it is UTF-8 text.
    #[must_use]
    pub fn header_text(&self, name: &str) -> Option<&str> {
        self.header(name)
            .and_then(|value| std::str::from_utf8(value).ok())
    }
}

/// Where a worker reads records from, with at-least-once delivery: a record is read again after a
/// restart until its offset is committed.
#[async_trait::async_trait]
pub trait MessageSource: std::fmt::Debug + Send + Sync {
    /// The records that arrive within `wait`, in the order of their partitions; empty when none did.
    async fn poll(&self, wait: Duration) -> Result<Vec<IncomingRecord>, MessagingError>;

    /// Commits the offsets after `records`: the next read of the group starts behind them.
    async fn commit(&self, records: &[IncomingRecord]) -> Result<(), MessagingError>;

    /// Leaves the group, so that the next member gets the partitions at once. It ends within a
    /// bounded time.
    async fn close(&self);
}

/// The source of a redrive: a member of a group of its own that reads a dead-letter topic once.
#[async_trait::async_trait]
pub trait DeadLetterSource: MessageSource {
    /// Whether the group holds no committed offset at all although its topic holds records: a read
    /// then starts at the oldest record, whether or not it was republished before.
    async fn never_committed(&self) -> Result<bool, MessagingError>;

    /// For each partition of the topic, the offset that the next record will get.
    async fn end_offsets(&self) -> Result<Vec<(i32, i64)>, MessagingError>;

    /// Whether the member holds a partition.
    async fn assigned(&self) -> bool;
}

/// The identity of a message for idempotence: the same event id with another type is another
/// message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageKey {
    /// The id of the event.
    pub event_id: Uuid,
    /// The wire name of the event type.
    pub event_type: String,
}

/// What the log says about a message that a worker is about to handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// Nobody handled the message: the caller owns it now, for the length of the lease. The token
    /// names this claim, so that a holder whose lease ran out cannot end the claim of the next.
    Started(Uuid),
    /// The message was handled already and is still remembered.
    Duplicate,
    /// Another worker holds the lease of the message.
    InFlight,
}

/// The log of the processed messages could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the log of the processed messages failed")]
pub struct ProcessedStoreError;

/// The log of the messages that were applied, so that a delivery that happens twice has its side
/// effect once.
#[async_trait::async_trait]
pub trait ProcessedMessages: std::fmt::Debug + Send + Sync {
    /// Takes the message, or reports why it cannot be taken. A lease that ran out is taken over.
    async fn claim(&self, key: &MessageKey) -> Result<Claim, ProcessedStoreError>;

    /// Marks the claimed message as applied, for as long as the retention of the log.
    /// Nothing happens when `claim` is no longer the claim of the message.
    async fn complete(&self, key: &MessageKey, claim: Uuid) -> Result<(), ProcessedStoreError>;

    /// Whether the message was applied and is still remembered. It takes no claim.
    async fn applied(&self, key: &MessageKey) -> Result<bool, ProcessedStoreError>;

    /// Gives the claimed message back after a failed attempt, so that the next attempt can take it.
    /// Nothing happens when `claim` is no longer the claim of the message.
    async fn release(&self, key: &MessageKey, claim: Uuid) -> Result<(), ProcessedStoreError>;
}

#[cfg(test)]
mod tests;
