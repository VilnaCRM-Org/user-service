//! The backlog reader against the in-memory broker of the client.

use std::time::Duration;

use krafka::testing::ApiKey;
use shared_domain::port::consumption::MessageSource as _;
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};

use super::*;
use crate::kafka::KrafkaPublisher;
use crate::kafka::consumer::{KrafkaSource, SourceConfig};
use crate::kafka::tests::{Broker, TOPIC, bounded_test};

const GROUP: &str = "service";
const DEAD: &str = "service.events.v1.dlq";

fn target(group: &str, topic: &str) -> BacklogTarget {
    BacklogTarget {
        group: group.to_owned(),
        topics: vec![topic.to_owned()],
    }
}

fn probe(broker: &Broker) -> KrafkaBacklog {
    KrafkaBacklog::on(
        broker.connector(),
        target(GROUP, TOPIC),
        target("service.redrive", DEAD),
    )
}

async fn produce(broker: &Broker, topic: &str, count: usize) {
    let publisher = KrafkaPublisher::on(broker.connector());
    for _ in 0..count {
        publisher
            .publish(OutgoingRecord {
                topic: topic.to_owned(),
                key: None,
                payload: b"x".to_vec(),
                headers: Vec::new(),
            })
            .await
            .unwrap();
    }
    drop(publisher);
}

/// Reads `count` records of `TOPIC` as the group and commits them.
async fn consume(broker: &Broker, count: usize) {
    let source = KrafkaSource::on(
        broker.connector(),
        SourceConfig {
            group: GROUP.to_owned(),
            topics: vec![TOPIC.to_owned()],
            max_records: 10,
        },
    );
    let mut records = Vec::new();
    for _ in 0..20 {
        records.extend(
            bounded_test(source.poll(Duration::from_secs(1)))
                .await
                .unwrap(),
        );
        if records.len() >= count {
            break;
        }
    }
    bounded_test(source.commit(&records)).await.unwrap();
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn without_a_commit_every_record_kept_counts() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    produce(&broker, TOPIC, 3).await;
    produce(&broker, DEAD, 2).await;

    let backlog = bounded_test(probe(&broker).backlog()).await;

    assert_eq!((backlog.lag, backlog.dead_letters), (Ok(3), Ok(2)));
}

#[tokio::test(start_paused = true)]
async fn committed_records_no_longer_count_and_the_next_read_sees_new_ones() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    produce(&broker, TOPIC, 2).await;
    consume(&broker, 2).await;
    let probe = probe(&broker);

    let caught_up = bounded_test(probe.backlog()).await;
    produce(&broker, TOPIC, 1).await;
    let behind_again = bounded_test(probe.backlog()).await;

    assert_eq!((caught_up.lag, caught_up.dead_letters), (Ok(0), Ok(0)));
    assert_eq!(behind_again.lag, Ok(1));
    drop(probe);
}

#[tokio::test(start_paused = true)]
async fn a_topic_that_does_not_exist_is_no_empty_backlog_and_leaves_the_other_fresh() {
    let broker = Broker::start(&[TOPIC]);

    let backlog = bounded_test(probe(&broker).backlog()).await;

    assert_eq!(
        (backlog.lag, backlog.dead_letters),
        (Ok(0), Err(ConsumerBacklogUnavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn a_broker_that_does_not_answer_fails_the_read_and_the_next_one_reconnects() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    produce(&broker, TOPIC, 1).await;
    let probe = probe(&broker);
    broker
        .fake
        .set_throttle(ApiKey::ListOffsets, Duration::from_secs(30));

    let failed = bounded_test(probe.backlog()).await;
    broker
        .fake
        .set_throttle(ApiKey::ListOffsets, Duration::ZERO);
    let answered = bounded_test(probe.backlog()).await;

    assert_eq!(failed.lag, Err(ConsumerBacklogUnavailable));
    assert_eq!(answered.lag, Ok(1));
    drop(probe);
}

#[test]
fn the_debug_output_names_the_groups_only() {
    let broker = Broker::start(&[TOPIC]);

    let shown = format!("{:?}", probe(&broker));

    assert!(shown.contains("service.redrive"));
}

#[test]
fn a_partition_without_an_answer_fails_the_read() {
    let refused: Result<u8, u8> = Err(3);

    for answer in [None, Some(&refused)] {
        assert!(matches!(answered(answer), Err(Failure::Broker)));
    }
    assert!(matches!(answered(Some(&Ok::<u8, u8>(3))), Ok(&3)));
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_retention_passed_counts_from_the_oldest_record_kept() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    produce(&broker, TOPIC, 1).await;
    consume(&broker, 1).await;
    produce(&broker, TOPIC, 4).await;
    // Retention dropped the first three records, two of them beyond the commit.
    broker
        .fake
        .with_state(|state| state.partition_mut(TOPIC, 0).unwrap().log_start_offset = 3);

    let backlog = bounded_test(probe(&broker).backlog()).await;

    assert_eq!(backlog.lag, Ok(2));
}

#[tokio::test(start_paused = true)]
async fn only_a_group_with_records_and_no_commit_starts_at_the_oldest() {
    let broker = Broker::start(&[TOPIC]);
    let kafka = broker.connector().connect().await.unwrap();
    let group = target(GROUP, TOPIC);
    let empty = uncommitted_records(&kafka, &group).await;
    produce(&broker, TOPIC, 1).await;
    let unread = uncommitted_records(&kafka, &group).await;
    consume(&broker, 1).await;
    let committed = uncommitted_records(&kafka, &group).await;

    assert!(matches!(
        (empty, unread, committed),
        (Ok(false), Ok(true), Ok(false))
    ));
    drop(kafka);
}

#[tokio::test(start_paused = true)]
async fn the_dead_letters_are_read_although_the_lag_cannot_be() {
    let broker = Broker::start(&[DEAD]);
    produce(&broker, DEAD, 2).await;

    let backlog = bounded_test(probe(&broker).backlog()).await;

    assert_eq!(
        (backlog.lag, backlog.dead_letters),
        (Err(ConsumerBacklogUnavailable), Ok(2))
    );
}

#[tokio::test(start_paused = true)]
async fn records_in_one_partition_and_a_commit_for_one_are_enough() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    assert!(broker.fake.create_topic("wide", 3));
    let kafka = broker.connector().connect().await.unwrap();
    let group = target(GROUP, "wide");
    produce(&broker, "wide", 1).await;

    // Only one of the three partitions holds a record.
    let one_holds_records = uncommitted_records(&kafka, &group).await;
    let source = KrafkaSource::on(
        broker.connector(),
        SourceConfig {
            group: GROUP.to_owned(),
            topics: vec!["wide".to_owned()],
            max_records: 10,
        },
    );
    let mut records = Vec::new();
    for _ in 0..20 {
        records = bounded_test(source.poll(Duration::from_secs(1)))
            .await
            .unwrap();
        if !records.is_empty() {
            break;
        }
    }
    bounded_test(source.commit(&records)).await.unwrap();
    // One partition has a commit, the two others none.
    let one_committed = uncommitted_records(&kafka, &group).await;

    assert!(matches!(
        (one_holds_records, one_committed),
        (Ok(true), Ok(false))
    ));
    drop((source, kafka));
}
