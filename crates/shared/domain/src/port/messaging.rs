//! Message-broker ports: a record that leaves the service, the one size limit of an event, the
//! trace context it carries, the health of the broker and the liveness mark of a worker loop.

/// Header that carries the event id of a record whose payload an operator cannot read.
pub const HEADER_EVENT_ID: &str = "x-event-id";

/// Header that carries the event type of a record.
pub const HEADER_EVENT_TYPE: &str = "x-event-type";

/// Header that carries the W3C trace context of the request that raised the event.
pub const HEADER_TRACE_PARENT: &str = "traceparent";

/// Header that names the media type of the record value.
pub const HEADER_CONTENT_TYPE: &str = "content-type";

/// The media type of every event envelope.
pub const CONTENT_TYPE_JSON: &str = "application/json";

/// The largest event the consumers read: the record value plus its `traceparent` value.
pub const RECORD_MAX_BYTES: usize = 65_536;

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

/// An event is larger than [`RECORD_MAX_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the event is {size} bytes, above the limit of {limit}")]
pub struct RecordTooLarge {
    /// Size of the event in bytes.
    pub size: usize,
    /// The limit in bytes.
    pub limit: usize,
}

/// The one size check of an event. The publisher and the outbox both call it, so that an event
/// the outbox accepts can always be published.
///
/// # Errors
///
/// [`RecordTooLarge`] when the value and the trace context together are above the limit.
pub const fn check_record_size(
    value: &[u8],
    trace_parent: Option<&str>,
) -> Result<(), RecordTooLarge> {
    let trace = match trace_parent {
        Some(text) => text.len(),
        None => 0,
    };
    let size = value.len().saturating_add(trace);
    if size > RECORD_MAX_BYTES {
        return Err(RecordTooLarge {
            size,
            limit: RECORD_MAX_BYTES,
        });
    }
    Ok(())
}

/// The broker did not take a record, or did not hand one out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MessagingError {
    /// The broker could not be reached or did not acknowledge in time; trying again can help.
    #[error("the message broker is unavailable")]
    Unavailable,
    /// The broker refused the record itself; trying again does not help.
    #[error("the message broker refused the record")]
    Rejected,
    /// A record batch at the position of a consumer cannot be read; the broker itself answers.
    #[error("a record batch cannot be read")]
    Unreadable,
}

/// Publishes records with an acknowledgement of every replica.
#[async_trait::async_trait]
pub trait MessagePublisher: std::fmt::Debug + Send + Sync {
    /// Writes the record and returns once the broker has acknowledged it.
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError>;
}

/// The trace context of the work in progress, as the value of a `traceparent` header.
pub trait TraceContext: std::fmt::Debug + Send + Sync {
    /// The context of the current request; `None` when there is none.
    fn trace_parent(&self) -> Option<String>;
}

/// The trace context of a process that records none.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTraceContext;

impl TraceContext for NoTraceContext {
    fn trace_parent(&self) -> Option<String> {
        None
    }
}

/// What the service last saw of the broker. Reading it never opens a connection, so a readiness
/// probe that is called often costs the broker nothing.
pub trait BrokerHealth: std::fmt::Debug + Send + Sync {
    /// Succeeds when the broker answered recently.
    ///
    /// # Errors
    ///
    /// [`MessagingError::Unavailable`] when it did not.
    fn check(&self) -> Result<(), MessagingError>;
}

/// The liveness mark of a worker loop: the loop beats once per round, and a probe reads its age.
pub trait Heartbeat: std::fmt::Debug + Send + Sync {
    /// Records that the loop is alive now. A failure to record is not an error of the loop: the
    /// probe then sees a stale mark.
    fn beat(&self);
}

#[cfg(test)]
mod tests;
