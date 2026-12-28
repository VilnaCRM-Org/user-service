//! The producer: idempotent, `acks=all`, one acknowledged write per call.
//!
//! It connects before its first call and again after a call that failed. Concurrent calls with no
//! producer build exactly one, and a failed call drops the producer it used only when no other call
//! has replaced it since. The whole call, the connect included, shares one deadline of the request
//! time-out.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use krafka::Record;
use krafka::producer::{Acks, Producer, ProducerBuilder};
use shared_domain::port::messaging::{MessagePublisher, MessagingError, OutgoingRecord};
use tokio::sync::Mutex;

use super::{BrokerState, Connector, Failure, KafkaSettings, timed_out};

/// The settings of the producer: every record is acknowledged by all in-sync replicas, retries
/// cannot duplicate or reorder (idempotence), nothing waits for a batch to fill, and the whole
/// delivery and the wait for metadata or buffer space share the request time-out.
fn configure(builder: ProducerBuilder, timeout: Duration) -> ProducerBuilder {
    builder
        .acks(Acks::All)
        .idempotent(true)
        .linger(Duration::ZERO)
        .delivery_timeout(timeout)
        .max_block(timeout)
        .metrics_push(false)
}

/// Writes records to Kafka.
pub struct KrafkaPublisher {
    connector: Connector,
    state: Option<Arc<BrokerState>>,
    producer: Mutex<Option<Arc<Producer>>>,
}

impl fmt::Debug for KrafkaPublisher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KrafkaPublisher")
            .finish_non_exhaustive()
    }
}

impl KrafkaPublisher {
    /// The publisher of `settings`. It builds no connection: the first call connects.
    #[must_use]
    pub fn new(settings: KafkaSettings) -> Self {
        Self::on(Connector::new(settings))
    }

    /// The same publisher, also noting in `state` every acknowledgement of the brokers.
    #[must_use]
    pub fn noting(mut self, state: Arc<BrokerState>) -> Self {
        self.state = Some(state);
        self
    }

    /// The publisher on the handles of `connector`.
    pub(crate) fn on(connector: Connector) -> Self {
        Self {
            connector,
            state: None,
            producer: Mutex::new(None),
        }
    }

    /// The producer, connected when there is none. The slot is held while it connects, so that
    /// concurrent callers wait for one connection instead of making one each.
    async fn producer(&self) -> Result<Arc<Producer>, Failure> {
        let mut slot = self.producer.lock().await;
        if let Some(producer) = slot.as_ref() {
            return Ok(Arc::clone(producer));
        }
        let timeout = self.connector.settings.request_timeout;
        let kafka = self.connector.connect().await?;
        let build = configure(kafka.producer(), timeout).build();
        let producer = Arc::new(build.await?);
        *slot = Some(Arc::clone(&producer));
        drop(slot);
        Ok(producer)
    }

    /// Drops the kept producer when it is `used`.
    async fn forget(&self, used: Option<Arc<Producer>>) {
        let Some(used) = used else {
            return;
        };
        let mut slot = self.producer.lock().await;
        if slot.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, &used)) {
            *slot = None;
        }
    }

    /// Writes the record within the request time-out. A failure forgets the producer that the
    /// call used, if it got that far.
    async fn write(&self, record: OutgoingRecord) -> Result<(), Failure> {
        let mut used = None;
        let timeout = self.connector.settings.request_timeout;
        let written = tokio::time::timeout(timeout, self.send(record, &mut used))
            .await
            .map_err(timed_out)
            .and_then(|sent| sent);
        if written.is_err() {
            self.forget(used.take()).await;
        }
        drop(used);
        if written.is_ok() {
            self.note();
        }
        written
    }

    fn note(&self) {
        if let Some(state) = &self.state {
            state.succeeded();
        }
    }

    /// Connects when needed, queues the record and waits for its acknowledgement.
    async fn send(
        &self,
        record: OutgoingRecord,
        used: &mut Option<Arc<Producer>>,
    ) -> Result<(), Failure> {
        let ready = self.producer().await?;
        *used = Some(Arc::clone(&ready));
        let sent = ready.send(into_record(record)).await;
        drop(ready);
        drop(sent?);
        Ok(())
    }
}

/// The client's record of an outgoing record.
fn into_record(outgoing: OutgoingRecord) -> Record {
    let mut record = Record::new(outgoing.topic, outgoing.payload);
    if let Some(key) = outgoing.key {
        record = record.key(key.into_bytes());
    }
    for (name, value) in outgoing.headers {
        record = record.header(name, value);
    }
    record
}

#[async_trait]
impl MessagePublisher for KrafkaPublisher {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        self.write(record)
            .await
            .map_err(|failure| failure.log("publish"))
    }
}

#[cfg(test)]
mod tests;
