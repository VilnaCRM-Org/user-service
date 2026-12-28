//! Ports of the gauges that are read on a timer: the backlog of the outbox and the backlogs of
//! the consumer on the broker.

use std::time::Duration;

/// What waits in the outbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutboxBacklog {
    /// Messages not yet published.
    pub pending: u64,
    /// Age of the oldest of them; zero when none waits.
    pub oldest_age: Duration,
}

/// The backlog could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the backlog of the outbox could not be read")]
pub struct BacklogUnavailable;

/// Reads the backlog of the outbox with one cheap query.
#[async_trait::async_trait]
pub trait OutboxBacklogProbe: std::fmt::Debug + Send + Sync {
    /// The backlog now.
    ///
    /// # Errors
    ///
    /// [`BacklogUnavailable`] when the database cannot answer.
    async fn backlog(&self) -> Result<OutboxBacklog, BacklogUnavailable>;
}

/// What waits on the broker for the consumer and for the operator. The two are read one by one, so
/// that a topic that cannot be read leaves the other value fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumerBacklog {
    /// Records that the consumer group has not committed yet.
    pub lag: Result<u64, ConsumerBacklogUnavailable>,
    /// Records of the dead-letter topic that no redrive has republished.
    pub dead_letters: Result<u64, ConsumerBacklogUnavailable>,
}

/// The offsets of the broker could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the offsets of the consumer or dead-letter topics could not be read")]
pub struct ConsumerBacklogUnavailable;

/// Reads the offsets of the broker and of the consumer groups; it commits nothing.
#[async_trait::async_trait]
pub trait ConsumerBacklogProbe: std::fmt::Debug + Send + Sync {
    /// The backlogs now; each is an error when the broker cannot answer for every partition of it.
    async fn backlog(&self) -> ConsumerBacklog;
}

#[cfg(test)]
mod tests;
