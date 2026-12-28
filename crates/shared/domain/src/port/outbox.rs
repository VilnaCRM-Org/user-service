//! Outbox port: the rows of the transactional outbox and the store that relays them.

use crate::port::messaging::{
    CONTENT_TYPE_JSON, HEADER_CONTENT_TYPE, HEADER_EVENT_ID, HEADER_EVENT_TYPE,
    HEADER_TRACE_PARENT, MessagePublisher, MessagingError, OutgoingRecord, RecordTooLarge,
    check_record_size,
};
use crate::value_object::uuid::Uuid;

/// One event to publish, as it is stored in the same transaction as the change that raised it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxMessage {
    /// The envelope id: the identity of the event on the wire.
    pub id: Uuid,
    /// Topic the message is published to.
    pub topic: String,
    /// Record key: the id of the aggregate, so that its events stay in order.
    pub key: String,
    /// Wire name of the event type.
    pub event_type: String,
    /// The JSON value of the record, published byte for byte.
    pub payload: String,
    /// The `traceparent` value of the request that raised the event.
    pub trace_parent: Option<String>,
}

impl OutboxMessage {
    /// The size limit of the event, checked with [`check_record_size`].
    ///
    /// # Errors
    ///
    /// [`RecordTooLarge`] when the event is above the limit.
    pub fn check_size(&self) -> Result<(), RecordTooLarge> {
        check_record_size(self.payload.as_bytes(), self.trace_parent.as_deref())
    }

    /// The record that carries the event to the broker.
    #[must_use]
    pub fn into_record(self) -> OutgoingRecord {
        let mut headers = vec![
            header(HEADER_EVENT_ID, self.id.to_string()),
            header(HEADER_EVENT_TYPE, self.event_type),
            header(HEADER_CONTENT_TYPE, CONTENT_TYPE_JSON.to_owned()),
        ];
        headers.extend(
            self.trace_parent
                .map(|value| header(HEADER_TRACE_PARENT, value)),
        );
        OutgoingRecord {
            topic: self.topic,
            key: Some(self.key),
            payload: self.payload.into_bytes(),
            headers,
        }
    }
}

fn header(name: &str, value: String) -> (String, Vec<u8>) {
    (name.to_owned(), value.into_bytes())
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
    /// Messages the broker took but that could not be marked: the lease on them ran out and
    /// another relay claimed them, so they will be published again (at least once).
    pub unmarked: usize,
    /// The failure that stopped the batch (the broker could not be reached): the rest of the rows
    /// stay pending, in order.
    pub failure: Option<MessagingError>,
    /// Rows the broker refused (a record that retrying does not help): each was released with its
    /// attempts counted, and the batch went on with the other keys.
    pub rejected: usize,
    /// The marking of the published rows failed twice, so they stay claimed until their lease runs
    /// out and are then published again.
    pub settle_failed: bool,
}

impl RelayReport {
    /// A batch that found nothing to publish.
    pub const IDLE: Self = Self {
        published: 0,
        unmarked: 0,
        failure: None,
        rejected: 0,
        settle_failed: false,
    };
}

/// The store that the relay reads.
#[async_trait::async_trait]
pub trait OutboxStore: std::fmt::Debug + Send + Sync {
    /// Claims up to `limit` pending messages under a lease, publishes them in order through
    /// `publisher` while holding no transaction and no connection, and marks each one published
    /// once the broker acknowledged it, if the lease is still its own. A broker that cannot be
    /// reached ends the batch; a record that the broker refuses is skipped and counted, and the
    /// batch goes on with the other keys. The claim on the rest is given back. A message is never
    /// claimed while an earlier message of the same key is unpublished.
    async fn relay_batch(
        &self,
        limit: u32,
        publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, OutboxStoreError>;
}

#[cfg(test)]
mod tests;
