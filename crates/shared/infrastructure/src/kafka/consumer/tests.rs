//! The consumer against the in-memory broker of the client.

use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};

use krafka::testing::{ApiKey, Control};
use test_support::log::LogRecorder;

use super::*;
use crate::kafka::KafkaSecurity;
use crate::kafka::KrafkaPublisher;
use crate::kafka::tests::{Broker, TOPIC, bounded_test, settings};

const GROUP: &str = "service";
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

/// Polls until `count` records arrived or a limit of rounds passed.
async fn read(source: &KrafkaSource, count: usize) -> Vec<IncomingRecord> {
    let mut records = Vec::new();
    for _ in 0..20 {
        records.extend(bounded_test(source.poll(WAIT)).await.unwrap());
        if records.len() >= count {
            break;
        }
    }
    records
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
    let broker = Broker::start(&[TOPIC]);
    let down = Connector::with_builder(settings(KafkaSecurity::Plaintext), || {
        krafka::Kafka::builder("127.0.0.1:1")
    });
    drop(broker);
    let source = KrafkaSource::on(down, config());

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
    record.headers = [("kept", Some(b"v".to_vec().into())), ("null", None)]
        .into_iter()
        .collect();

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

/// Writes one record that is small on the wire and `size` bytes once decompressed.
async fn produce_compressed(broker: &Broker, size: usize) {
    let kafka = broker.fake.kafka().connect().await.unwrap();
    let producer = kafka
        .producer()
        .compression(krafka::Compression::Gzip)
        .max_request_size(size.saturating_mul(2))
        .build()
        .await
        .unwrap();
    let written = producer
        .send(krafka::producer::Record::new(TOPIC, vec![0_u8; size]))
        .await
        .unwrap();
    assert_eq!(written.partition, 0);
    drop((producer, kafka));
}

/// A batch that would take too much memory is not read. The consumer stays in its group, so that
/// its other partitions go on, and the failure repeats until an operator moves the offset.
#[tokio::test(start_paused = true)]
async fn a_batch_above_the_decompression_limit_is_refused_and_the_member_is_kept() {
    let broker = Broker::start(&[TOPIC]);
    produce_compressed(&broker, MAX_BATCH_BYTES.saturating_add(1)).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let first = bounded_test(source.fetch(WAIT)).await;
    let kept = source.consumer.lock().await.clone().unwrap();
    let second = bounded_test(source.fetch(WAIT)).await;

    assert_eq!(first.map(|_| ()), Err(Failure::Undecodable));
    assert_eq!(second.map(|_| ()), Err(Failure::Undecodable));
    assert!(Arc::ptr_eq(
        &kept,
        &source.consumer.lock().await.clone().unwrap()
    ));
    drop((source, kept));
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_consumer_has_left_its_group() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());
    bounded_test(source.fetch(WAIT)).await.unwrap();
    let kept = source.consumer.lock().await.clone().unwrap();

    bounded_test(source.forget(&kept)).await;

    assert!(bounded_test(kept.poll(WAIT)).await.is_err());
    drop((source, kept));
}

#[tokio::test(start_paused = true)]
async fn the_end_of_each_partition_is_the_offset_of_the_next_record() {
    let broker = Broker::start(&[TOPIC]);
    produce(&broker, &["one", "two"]).await;
    let source = KrafkaSource::on(broker.connector(), config());

    let ends = bounded_test(DeadLetterSource::end_offsets(&source)).await;

    assert_eq!(ends, Ok(vec![(0, 2)]));
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn a_source_holds_partitions_only_while_it_is_a_member() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());
    let before = DeadLetterSource::assigned(&source).await;
    bounded_test(source.close()).await;

    bounded_test(source.fetch(WAIT)).await.unwrap();
    let joined = DeadLetterSource::assigned(&source).await;
    bounded_test(source.close()).await;

    assert_eq!(
        (before, joined, DeadLetterSource::assigned(&source).await),
        (false, true, false)
    );
    drop(source);
}

#[tokio::test(start_paused = true)]
async fn offsets_of_a_broker_that_cannot_be_reached_are_unavailable() {
    let broker = Broker::start(&[]);
    let source = KrafkaSource::on(broker.connector(), config());

    let committed = bounded_test(source.never_committed()).await;
    let ends = bounded_test(source.end_offsets()).await;

    assert_eq!(committed, Err(MessagingError::Unavailable));
    assert_eq!(ends, Err(MessagingError::Unavailable));
    drop(source);
}

/// A broker that does not answer must not hold the shutdown longer than the request time-out.
#[tokio::test(start_paused = true)]
async fn a_close_that_the_broker_does_not_answer_is_given_up_and_logged() {
    let broker = Broker::start(&[TOPIC]);
    let source = KrafkaSource::on(broker.connector(), config());
    bounded_test(source.fetch(WAIT)).await.unwrap();
    broker
        .fake
        .on(ApiKey::LeaveGroup, |_request| Control::Silence);
    let (recorder, _guard) = LogRecorder::install();

    bounded_test(source.close()).await;

    assert!(recorder.lines().iter().any(|line| {
        line.message == "kafka call failed" && line.field("operation") == Some("close")
    }));
    drop(source);
}

#[test]
fn a_batch_may_decompress_to_eight_mebibytes() {
    assert_eq!(MAX_BATCH_BYTES, 8_388_608);
}
