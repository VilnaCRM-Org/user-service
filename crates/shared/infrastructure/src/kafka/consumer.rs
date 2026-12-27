//! The consumer: a member of a consumer group that reads records and commits offsets by hand.
//!
//! It connects before its first poll and again after a poll that failed, so a broker that was down
//! is picked up on the next round. Nothing is committed by the client on its own: the loop commits
//! the offsets after the records it handled, which makes delivery at least once.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use async_trait::async_trait;
use krafka::ConsumerRecord;
use krafka::consumer::{
    AutoOffsetReset, Consumer, IsolationLevel, OffsetAndMetadata, TopicPartition,
};
use shared_domain::port::consumption::{DeadLetterSource, IncomingRecord, MessageSource};
use shared_domain::port::messaging::MessagingError;
use tokio::sync::Mutex;

use super::backlog::{BacklogTarget, end_offsets, uncommitted_records};
use super::{Connector, Failure, KafkaSettings, timed_out};

/// The group, the topics and the size of a poll of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceConfig {
    /// The consumer group.
    pub group: String,
    /// The topics the group member reads.
    pub topics: Vec<String>,
    /// The most records one poll hands out.
    pub max_records: u16,
}

/// Reads records of a consumer group.
pub struct KrafkaSource {
    connector: Connector,
    config: SourceConfig,
    consumer: Mutex<Option<Arc<Consumer>>>,
}

impl fmt::Debug for KrafkaSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KrafkaSource")
            .field("group", &self.config.group)
            .field("topics", &self.config.topics)
            .finish_non_exhaustive()
    }
}

impl KrafkaSource {
    /// The source of `config`. It builds no connection: the first poll connects.
    #[must_use]
    pub fn new(settings: KafkaSettings, config: SourceConfig) -> Self {
        Self::on(Connector::new(settings), config)
    }

    pub(crate) fn on(connector: Connector, config: SourceConfig) -> Self {
        Self {
            connector,
            config,
            consumer: Mutex::new(None),
        }
    }

    /// The consumer, connected and subscribed when there is none.
    async fn consumer(&self) -> Result<Arc<Consumer>, Failure> {
        let mut slot = self.consumer.lock().await;
        if let Some(consumer) = slot.as_ref() {
            return Ok(Arc::clone(consumer));
        }
        let kafka = self.connector.connect().await?;
        let timeout = self.connector.settings.request_timeout;
        let consumer = kafka
            .consumer(self.config.group.as_str())
            .auto_offset_reset(AutoOffsetReset::Earliest)
            .enable_auto_commit(false)
            .isolation_level(IsolationLevel::ReadCommitted)
            .max_poll_records(i32::from(self.config.max_records))
            .metrics_push(false)
            .build()
            .await?;
        tokio::time::timeout(timeout, consumer.subscribe(&self.config.topics))
            .await
            .map_err(timed_out)??;
        let consumer = Arc::new(consumer);
        *slot = Some(Arc::clone(&consumer));
        drop(slot);
        Ok(consumer)
    }

    /// Drops the kept consumer when it is `used`.
    async fn forget(&self, used: &Arc<Consumer>) {
        let mut slot = self.consumer.lock().await;
        if slot.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, used)) {
            *slot = None;
        }
    }

    async fn history_without_a_commit(&self) -> Result<bool, Failure> {
        let kafka = self.connector.connect().await?;
        let target = BacklogTarget {
            group: self.config.group.clone(),
            topics: self.config.topics.clone(),
        };
        let timeout = self.connector.settings.request_timeout;
        tokio::time::timeout(timeout, uncommitted_records(&kafka, &target))
            .await
            .map_err(timed_out)?
    }

    async fn ends(&self) -> Result<Vec<(i32, i64)>, Failure> {
        let kafka = self.connector.connect().await?;
        let timeout = self.connector.settings.request_timeout;
        tokio::time::timeout(timeout, end_offsets(&kafka, &self.config.topics))
            .await
            .map_err(timed_out)?
    }

    /// Leaves the group with the kept consumer, within the request time-out.
    async fn leave(&self) -> Result<(), Failure> {
        let Some(consumer) = self.consumer.lock().await.take() else {
            return Ok(());
        };
        let timeout = self.connector.settings.request_timeout;
        let closed = tokio::time::timeout(timeout, consumer.close())
            .await
            .map_err(timed_out)?;
        drop(consumer);
        Ok(closed?)
    }

    /// One poll: connects when needed and waits for records at most `wait`. A failure forgets the
    /// consumer, so that the next poll connects again.
    async fn fetch(&self, wait: Duration) -> Result<Vec<IncomingRecord>, Failure> {
        let consumer = self.consumer().await?;
        let limit = wait.saturating_add(self.connector.settings.request_timeout);
        let outcome = tokio::time::timeout(limit, consumer.poll(wait))
            .await
            .map_err(timed_out)
            .and_then(|records| records.map_err(Failure::from));
        if outcome.is_err() {
            self.forget(&consumer).await;
        }
        drop(consumer);
        outcome.map(|records| records.into_iter().map(incoming).collect())
    }

    /// Commits the offset behind each of `records`.
    async fn commit_after(&self, records: &[IncomingRecord]) -> Result<(), Failure> {
        let kept = self.consumer.lock().await.clone();
        let consumer = kept.ok_or(Failure::Broker)?;
        let timeout = self.connector.settings.request_timeout;
        let committed =
            tokio::time::timeout(timeout, consumer.commit_offsets(next_offsets(records)))
                .await
                .map_err(timed_out)?;
        if let Err(error) = committed {
            self.forget(&consumer).await;
            drop(consumer);
            return Err(Failure::from(error));
        }
        drop(consumer);
        Ok(())
    }
}

/// The record of the port for a record of the client. A header with no value is dropped.
fn incoming(record: ConsumerRecord) -> IncomingRecord {
    IncomingRecord {
        topic: record.topic.to_string(),
        partition: record.partition,
        offset: record.offset,
        key: record
            .key
            .map(|key| String::from_utf8_lossy(&key).into_owned()),
        payload: record.value.map_or_default(|value| value.to_vec()),
        headers: record
            .headers
            .into_iter()
            .filter_map(|(name, value)| value.map(|value| (name, value.to_vec())))
            .collect(),
        published_at: u64::try_from(record.timestamp)
            .ok()
            .and_then(|millis| UNIX_EPOCH.checked_add(Duration::from_millis(millis))),
    }
}

/// For each topic and partition of `records`, the offset after the last of them.
fn next_offsets(records: &[IncomingRecord]) -> Vec<(TopicPartition, OffsetAndMetadata)> {
    let mut last: BTreeMap<(&str, i32), i64> = BTreeMap::new();
    for record in records {
        let next = record.offset.saturating_add(1);
        let slot = last
            .entry((record.topic.as_str(), record.partition))
            .or_insert(next);
        *slot = (*slot).max(next);
    }
    last.into_iter()
        .map(|((topic, partition), offset)| {
            (
                TopicPartition::new(topic, partition),
                OffsetAndMetadata::new(offset),
            )
        })
        .collect()
}

#[async_trait]
impl MessageSource for KrafkaSource {
    async fn poll(&self, wait: Duration) -> Result<Vec<IncomingRecord>, MessagingError> {
        self.fetch(wait)
            .await
            .map_err(|failure| failure.log("poll"))
    }

    async fn commit(&self, records: &[IncomingRecord]) -> Result<(), MessagingError> {
        self.commit_after(records)
            .await
            .map_err(|failure| failure.log("commit"))
    }
}

#[async_trait]
impl DeadLetterSource for KrafkaSource {
    async fn never_committed(&self) -> Result<bool, MessagingError> {
        self.history_without_a_commit()
            .await
            .map_err(|failure| failure.log("offsets"))
    }

    async fn assigned(&self) -> bool {
        let kept = self.consumer.lock().await.clone();
        match kept {
            Some(consumer) => !consumer.assignment().await.is_empty(),
            None => false,
        }
    }

    async fn end_offsets(&self) -> Result<Vec<(i32, i64)>, MessagingError> {
        self.ends().await.map_err(|failure| failure.log("offsets"))
    }

    async fn close(&self) {
        if let Err(failure) = self.leave().await {
            failure.log("close");
        }
    }
}

#[cfg(test)]
mod tests;
