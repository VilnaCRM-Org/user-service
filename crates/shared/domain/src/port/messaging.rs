//! Message-broker port: a record that leaves the service, and the liveness mark of a worker loop.

/// Header that carries the event id of a record whose payload an operator cannot read.
pub const HEADER_EVENT_ID: &str = "x-event-id";

/// Header that carries the event type of a record.
pub const HEADER_EVENT_TYPE: &str = "x-event-type";

/// A record to publish: where it goes, its key, its value and its headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingRecord {
    /// Topic the record is written to.
    pub topic: String,
    /// Partitioning key: records of one key stay in order.
    pub key: Option<String>,
    /// The value of the record.
    pub payload: Vec<u8>,
    /// Headers, in order.
    pub headers: Vec<(String, Vec<u8>)>,
}

/// The broker did not take a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MessagingError {
    /// The broker could not be reached or did not acknowledge in time; trying again can help.
    #[error("the message broker is unavailable")]
    Unavailable,
    /// The broker refused the record itself; trying again does not help.
    #[error("the message broker refused the record")]
    Rejected,
}

/// Publishes records with an acknowledgement of every replica.
#[async_trait::async_trait]
pub trait MessagePublisher: std::fmt::Debug + Send + Sync {
    /// Writes the record and returns once the broker has acknowledged it.
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError>;
}

/// The liveness mark of a worker loop: the loop beats once per round, and a probe reads its age.
pub trait Heartbeat: std::fmt::Debug + Send + Sync {
    /// Records that the loop is alive now. A failure to record is not an error of the loop: the
    /// probe then sees a stale mark.
    fn beat(&self);
}

#[cfg(test)]
mod tests;
