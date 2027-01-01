//! The consumer against the in-memory broker of the client.

use krafka::testing::{ApiKey, Control};
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};
use test_support::log::LogRecorder;

use super::*;
use crate::kafka::KafkaSecurity;
use crate::kafka::KrafkaPublisher;
use crate::kafka::tests::{Broker, TOPIC, bounded_test, read, settings};

const GROUP: &str = "user-service";
const WAIT: Duration = Duration::from_secs(1);

fn config() -> SourceConfig {
    SourceConfig {
        group: GROUP.to_owned(),
        topics: vec![TOPIC.to_owned()],
        max_records: 10,
    }
}

async fn produce(broker: &Broker, payloads: &[&str]) {
    let publisher = KrafkaPublisher::on(broker.connector());
    for payload in payloads {
        publisher
            .publish(OutgoingRecord {
                topic: TOPIC.to_owned(),
                key: Some("user-1".to_owned()),
                payload: payload.as_bytes().to_vec(),
                headers: vec![("x-event-type".to_owned(), b"user.registered".to_vec())],
            })
            .await
            .unwrap();
    }
    drop(publisher);
}

/// The connector of a broker that nothing listens for.
fn down() -> Connector {
    Connector::with_builder(settings(KafkaSecurity::Plaintext), || {
        krafka::Kafka::builder("127.0.0.1:1")
    })
}

/// The calls that `recorder` saw fail, as their operation and reason; the client logs lines too.
fn failed_calls(recorder: &LogRecorder) -> Vec<(String, String)> {
    let word = |line: &test_support::log::LogLine, name: &str| {
        line.field(name).unwrap_or_default().to_owned()
    };
    recorder
        .lines()
        .iter()
        .filter(|line| line.message == "kafka call failed")
        .map(|line| (word(line, "operation"), word(line, "reason")))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn records_are_read_with_their_key_headers_and_position() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one", "two"]).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let records = read(&source, 2).await;

    assert_eq!(records.len(), 2);
    assert_eq!(records[0].topic, TOPIC);
    assert_eq!(records[0].key.as_deref(), Some("user-1"));
    assert_eq!(records[0].payload, b"one");
    assert_eq!(
        records[0].header_text("x-event-type"),
        Some("user.registered")
    );
    assert_eq!((records[0].partition, records[0].offset), (0, 0));
    assert_eq!(records[1].offset, 1);
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn records_carry_the_time_they_were_written() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let records = read(&source, 1).await;

    assert!(records[0].published_at.is_some_and(|at| at > UNIX_EPOCH));
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn the_end_of_each_partition_is_the_offset_of_the_next_record() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one", "two"]).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let ends = bounded_test(source.end_offsets()).await.unwrap();

    assert_eq!(ends.iter().map(|(_, end)| end).sum::<i64>(), 2);
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn the_offsets_of_the_topic_cannot_be_read_without_a_broker() {
    let (recorder, _guard) = LogRecorder::install();
    let source = KrafkaSource::on(down(), config());

    let ends = bounded_test(source.end_offsets()).await;
    let history = bounded_test(source.never_committed()).await;

    assert_eq!(ends, Err(MessagingError::Unavailable));
    assert_eq!(history, Err(MessagingError::Unavailable));
    let failed = ("offsets".to_owned(), "broker".to_owned());
    assert_eq!(failed_calls(&recorder), [failed.clone(), failed]);
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn only_records_without_any_commit_of_the_group_are_a_history_without_a_commit() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());

    let empty = bounded_test(source.never_committed()).await;
    produce(&broker, &["one"]).await;
    let unread = bounded_test(source.never_committed()).await;
    let records = read(&source, 1).await;
    bounded_test(source.commit(&records)).await.unwrap();
    let committed = bounded_test(source.never_committed()).await;

    assert_eq!((empty, unread, committed), (Ok(false), Ok(true), Ok(false)));
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_source_has_partitions_from_its_first_poll_until_it_is_closed() {
    let (recorder, _guard) = LogRecorder::install();
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let without_a_consumer = source.assigned().await;
    drop(bounded_test(source.consumer()).await.unwrap());
    let before_a_poll = source.assigned().await;
    read(&source, 1).await;
    let after_a_poll = source.assigned().await;
    bounded_test(source.close()).await;
    let after_the_close = source.assigned().await;

    assert_eq!(
        [
            without_a_consumer,
            before_a_poll,
            after_a_poll,
            after_the_close
        ],
        [false, false, true, false]
    );
    assert_eq!(broker.fake.leave_group_members().len(), 1);
    assert_eq!(failed_calls(&recorder), []);
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_leave_that_the_broker_does_not_answer_is_logged_and_the_source_is_closed() {
    let (recorder, _guard) = LogRecorder::install();
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let source = KrafkaSource::on(broker.connector(), config());
    read(&source, 1).await;
    broker
        .fake
        .on(ApiKey::LeaveGroup, |_request| Control::Silence);

    bounded_test(source.close()).await;

    assert!(source.consumer.lock().await.is_none());
    assert_eq!(
        failed_calls(&recorder),
        [("close".to_owned(), "timeout".to_owned())]
    );
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn committed_records_are_not_read_again_by_the_group() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one", "two"]).await;
    let first = KrafkaSource::on(broker.connector(), config());
    let records = read(&first, 2).await;
    bounded_test(first.commit(&records)).await.unwrap();
    drop(first);

    let second = KrafkaSource::on(broker.connector(), config());
    produce(&broker, &["three"]).await;
    let again = read(&second, 1).await;

    assert_eq!(again.len(), 1);
    assert_eq!(again[0].payload, b"three");
    drop(second);
}

#[tokio::test(start_paused = true)]
async fn records_that_were_not_committed_are_read_again() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let first = KrafkaSource::on(broker.connector(), config());
    assert_eq!(read(&first, 1).await.len(), 1);
    drop(first);

    let second = KrafkaSource::on(broker.connector(), config());

    assert_eq!(read(&second, 1).await[0].payload, b"one");
}

#[tokio::test(start_paused = true)]
async fn a_failed_poll_is_unavailable_and_the_next_poll_connects_again() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let source = KrafkaSource::on(broker.connector(), config());
    let first = bounded_test(source.consumer()).await.unwrap();
    first.close().await.unwrap();
    drop(first);

    let failed = bounded_test(source.poll(WAIT)).await;
    let recovered = read(&source, 1).await;

    assert_eq!(failed, Err(MessagingError::Unavailable));
    assert_eq!(recovered.len(), 1);
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_failed_commit_is_unavailable_and_forgets_the_consumer() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one"]).await;
    let source = KrafkaSource::on(broker.connector(), config());
    let records = read(&source, 1).await;
    let kept = bounded_test(source.consumer()).await.unwrap();
    kept.close().await.unwrap();
    drop(kept);

    let outcome = bounded_test(source.commit(&records)).await;

    assert_eq!(outcome, Err(MessagingError::Unavailable));
    assert!(source.consumer.lock().await.is_none());
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_commit_before_any_poll_is_unavailable() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());

    let outcome = bounded_test(source.commit(&[])).await;

    assert_eq!(outcome, Err(MessagingError::Unavailable));
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_source_that_cannot_connect_polls_unavailable() {
    let source = KrafkaSource::on(down(), config());

    let outcome = bounded_test(source.poll(WAIT)).await;

    assert_eq!(outcome, Err(MessagingError::Unavailable));
    drop(source);
}

#[test]
fn the_offset_after_the_last_record_of_each_partition_is_committed() {
    let record = |topic: &str, partition: i32, offset: i64| IncomingRecord {
        topic: topic.to_owned(),
        partition,
        offset,
        key: None,
        payload: Vec::new(),
        headers: Vec::new(),
        published_at: None,
    };
    let records = [
        record("a", 0, 4),
        record("a", 0, 9),
        record("a", 0, 6),
        record("a", 1, 2),
        record("b", 0, i64::MAX),
    ];

    let offsets: Vec<(String, i32, i64)> = next_offsets(&records)
        .into_iter()
        .map(|(partition, offset)| (partition.topic, partition.partition, offset.offset))
        .collect();

    assert_eq!(
        offsets,
        vec![
            ("a".to_owned(), 0, 10),
            ("a".to_owned(), 1, 3),
            ("b".to_owned(), 0, i64::MAX),
        ]
    );
}

#[tokio::test]
async fn the_debug_output_names_the_group_and_the_topics_only() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());

    let shown = format!("{source:?}");

    assert!(shown.contains(GROUP));
    assert!(shown.contains(TOPIC));
    drop(source);
}

#[tokio::test]
async fn a_record_without_a_value_or_a_valueless_header_is_read_as_empty() {
    let mut record = ConsumerRecord::new(TOPIC, 3, 11, None, None);
    record.headers = vec![
        ("kept".to_owned(), Some(b"v".to_vec().into())),
        ("null".to_owned(), None),
    ];

    let read = incoming(record);

    assert_eq!((read.partition, read.offset), (3, 11));
    assert_eq!(read.payload, Vec::<u8>::new());
    assert_eq!(read.key, None);
    assert_eq!(read.headers, vec![("kept".to_owned(), b"v".to_vec())]);
}

#[tokio::test(start_paused = true)]
async fn forgetting_a_consumer_that_was_replaced_keeps_the_new_one() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());
    let first = bounded_test(source.consumer()).await.unwrap();
    source.forget(&first).await;
    let second = bounded_test(source.consumer()).await.unwrap();

    source.forget(&first).await;

    assert!(Arc::ptr_eq(
        source.consumer.lock().await.as_ref().unwrap(),
        &second
    ));
    drop((first, second, source));
}
