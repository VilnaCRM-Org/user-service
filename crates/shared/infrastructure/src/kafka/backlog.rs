//! The backlogs that the broker knows: how far the consumer group is behind the end of its topics,
//! and how many dead letters no redrive has republished.
//!
//! Both are read with the admin requests `ListOffsets` and `OffsetFetch`: nothing is joined,
//! fetched or committed, so a stalled consumer still shows its lag. A partition that cannot be
//! answered fails the whole read, because a sum without it would hide a backlog.

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use krafka::Kafka;
use krafka::admin::{
    DescribeTopicsOptions, ListConsumerGroupOffsetsOptions, ListOffsetsOptions, ListedOffset,
    OffsetSpec, TopicPartition,
};
use shared_domain::port::sampling::{
    ConsumerBacklog, ConsumerBacklogProbe, ConsumerBacklogUnavailable,
};
use tokio::sync::Mutex;

use super::{Connector, Failure, KafkaSettings, timed_out};

/// A consumer group and the topics it is measured on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogTarget {
    /// The consumer group whose commits count.
    pub group: String,
    /// The topics of the group.
    pub topics: Vec<String>,
}

/// Reads the backlogs over one kept connection.
pub struct KrafkaBacklog {
    connector: Connector,
    consumed: BacklogTarget,
    dead: BacklogTarget,
    kept: Mutex<Option<Kafka>>,
}

impl fmt::Debug for KrafkaBacklog {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KrafkaBacklog")
            .field("consumed", &self.consumed)
            .field("dead", &self.dead)
            .finish_non_exhaustive()
    }
}

impl KrafkaBacklog {
    /// The reader of the lag of `consumed` and of the dead letters of `dead`. It builds no
    /// connection: the first read connects.
    #[must_use]
    pub fn new(settings: KafkaSettings, consumed: BacklogTarget, dead: BacklogTarget) -> Self {
        Self::on(Connector::new(settings), consumed, dead)
    }

    pub(crate) fn on(connector: Connector, consumed: BacklogTarget, dead: BacklogTarget) -> Self {
        Self {
            connector,
            consumed,
            dead,
            kept: Mutex::new(None),
        }
    }

    /// Both backlogs, one after the other; a failure lets the connection go, so the next read
    /// connects anew.
    async fn read(&self) -> ConsumerBacklog {
        let mut kept = self.kept.lock().await;
        let lag = self.ask(&mut kept, &self.consumed).await;
        let dead_letters = self.ask(&mut kept, &self.dead).await;
        drop(kept);
        ConsumerBacklog { lag, dead_letters }
    }

    /// One backlog, read over the kept handle, which a first read makes.
    async fn ask(
        &self,
        kept: &mut Option<Kafka>,
        target: &BacklogTarget,
    ) -> Result<u64, ConsumerBacklogUnavailable> {
        let outcome = self.over(kept, target).await;
        outcome.map_err(|failure| {
            *kept = None;
            failure.log("backlog");
            ConsumerBacklogUnavailable
        })
    }

    async fn over(&self, kept: &mut Option<Kafka>, target: &BacklogTarget) -> Result<u64, Failure> {
        let kafka = match *kept {
            Some(ref kafka) => kafka,
            None => kept.insert(self.connector.connect().await?),
        };
        let timeout = self.connector.settings.request_timeout;
        tokio::time::timeout(timeout, behind(kafka, target))
            .await
            .map_err(timed_out)?
    }
}

/// Every partition of `topics`.
async fn partitions(kafka: &Kafka, topics: &[String]) -> Result<Vec<TopicPartition>, Failure> {
    let described = kafka
        .admin()
        .describe_topics(topics, DescribeTopicsOptions::default())
        .await?;
    let mut partitions = Vec::new();
    for topic in topics {
        let description = described.get(topic).ok_or(Failure::Broker)?;
        let description = description.as_ref().map_err(|_refused| Failure::Broker)?;
        partitions.extend(
            description
                .partitions
                .iter()
                .map(|partition| TopicPartition::new(topic.as_str(), partition.partition)),
        );
    }
    Ok(partitions)
}

/// One offset of every partition of `partitions`, as `spec` names it.
async fn offsets(
    kafka: &Kafka,
    partitions: &[TopicPartition],
    spec: OffsetSpec,
) -> Result<HashMap<TopicPartition, krafka::Result<ListedOffset>>, Failure> {
    let specs: Vec<_> = partitions.iter().map(|tp| (tp.clone(), spec)).collect();
    let listed = kafka
        .admin()
        .list_offsets(specs, ListOffsetsOptions::default())
        .await?;
    Ok(listed)
}

/// For each partition of `topics`, the offset that the next record will get.
pub(crate) async fn end_offsets(
    kafka: &Kafka,
    topics: &[String],
) -> Result<Vec<(i32, i64)>, Failure> {
    let partitions = partitions(kafka, topics).await?;
    let ends = offsets(kafka, &partitions, OffsetSpec::Latest).await?;
    partitions
        .iter()
        .map(|partition| Ok((partition.partition, answered(ends.get(partition))?.offset)))
        .collect()
}

/// The offsets of one partition: the oldest record kept, the end, and the commit of the group.
struct Position {
    start: i64,
    end: i64,
    commit: Option<i64>,
}

/// The offsets of every partition of the topics of `target`, with the commits of its group.
async fn positions(kafka: &Kafka, target: &BacklogTarget) -> Result<Vec<Position>, Failure> {
    let partitions = partitions(kafka, &target.topics).await?;
    let starts = offsets(kafka, &partitions, OffsetSpec::Earliest).await?;
    let ends = offsets(kafka, &partitions, OffsetSpec::Latest).await?;
    let committed = kafka
        .admin()
        .list_consumer_group_offsets(
            target.group.as_str(),
            ListConsumerGroupOffsetsOptions::default().partitions(partitions.clone()),
        )
        .await?;
    partitions
        .iter()
        .map(|partition| {
            Ok(Position {
                start: answered(starts.get(partition))?.offset,
                end: answered(ends.get(partition))?.offset,
                commit: answered(committed.get(partition))?.offset,
            })
        })
        .collect()
}

/// The records of the topics of `target` behind which its group has committed nothing. A partition
/// without a commit, or with one that retention has passed, counts from the oldest record kept.
async fn behind(kafka: &Kafka, target: &BacklogTarget) -> Result<u64, Failure> {
    let mut total = 0_u64;
    for position in positions(kafka, target).await? {
        let from = position
            .commit
            .map_or(position.start, |commit| commit.max(position.start));
        let pending = position.end.saturating_sub(from);
        total = total.saturating_add(u64::try_from(pending).unwrap_or(0));
    }
    Ok(total)
}

/// Whether the topics of `target` hold records and its group committed no offset for any partition.
pub(crate) async fn uncommitted_records(
    kafka: &Kafka,
    target: &BacklogTarget,
) -> Result<bool, Failure> {
    let positions = positions(kafka, target).await?;
    let committed = positions.iter().any(|position| position.commit.is_some());
    let records = positions
        .iter()
        .any(|position| position.end > position.start);
    Ok(records && !committed)
}

/// The answer of the broker for one partition; a partition without one fails the read.
const fn answered<T, E>(answer: Option<&Result<T, E>>) -> Result<&T, Failure> {
    match answer {
        Some(Ok(answer)) => Ok(answer),
        _ => Err(Failure::Broker),
    }
}

#[async_trait]
impl ConsumerBacklogProbe for KrafkaBacklog {
    async fn backlog(&self) -> ConsumerBacklog {
        self.read().await
    }
}

#[cfg(test)]
mod tests;
