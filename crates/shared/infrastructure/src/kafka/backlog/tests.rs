//! The backlog reader against the in-memory broker of the client.

use std::time::Duration;

use krafka::testing::ApiKey;
use shared_domain::port::consumption::MessageSource as _;
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};

use super::*;
use crate::kafka::KrafkaPublisher;
use crate::kafka::consumer::{KrafkaSource, SourceConfig};
use crate::kafka::tests::{Broker, TOPIC, bounded_test};

const GROUP: &str = "user-service";
const DEAD: &str = "user.events.v1.dlq";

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
        target("user-service.redrive", DEAD),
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

    let backlog = bounded_test(probe(&broker).backlog()).await.unwrap();

    assert_eq!((backlog.lag, backlog.dead_letters), (3, 2));
}

#[tokio::test(start_paused = true)]
async fn committed_records_no_longer_count_and_the_next_read_sees_new_ones() {
    let broker = Broker::start(&[TOPIC, DEAD]);
    produce(&broker, TOPIC, 2).await;
    consume(&broker, 2).await;
    let probe = probe(&broker);

    let caught_up = bounded_test(probe.backlog()).await.unwrap();
    produce(&broker, TOPIC, 1).await;
    let behind_again = bounded_test(probe.backlog()).await.unwrap();

    assert_eq!((caught_up.lag, caught_up.dead_letters), (0, 0));
    assert_eq!(behind_again.lag, 1);
    drop(probe);
}

#[tokio::test(start_paused = true)]
async fn a_topic_that_does_not_exist_is_no_empty_backlog() {
    let broker = Broker::start(&[TOPIC]);

    let backlog = bounded_test(probe(&broker).backlog()).await;

    assert_eq!(backlog, Err(ConsumerBacklogUnavailable));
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
    let answered = bounded_test(probe.backlog()).await.unwrap();

    assert_eq!(failed, Err(ConsumerBacklogUnavailable));
    assert_eq!(answered.lag, 1);
    drop(probe);
}

#[test]
fn the_debug_output_names_the_groups_only() {
    let broker = Broker::start(&[TOPIC]);

    let shown = format!("{:?}", probe(&broker));

    assert!(shown.contains("user-service.redrive"));
}

#[test]
fn a_partition_without_an_answer_fails_the_read() {
    let refused: Result<u8, u8> = Err(3);

    for answer in [None, Some(&refused)] {
        assert!(matches!(answered(answer), Err(Failure::Broker)));
    }
    assert!(matches!(answered(Some(&Ok::<u8, u8>(3))), Ok(&3)));
}
