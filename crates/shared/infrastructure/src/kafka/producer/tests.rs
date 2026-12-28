//! The producer against the in-memory broker of the client.

use krafka::error::ErrorCode;
use krafka::testing::{ApiKey, Control};
use shared_domain::port::messaging::BrokerHealth as _;

use super::*;
use crate::kafka::tests::{Broker, TOPIC, bounded_test, settings};
use crate::kafka::{KafkaSecurity, KafkaSettings};

fn record(key: Option<&str>, payload: &str) -> OutgoingRecord {
    OutgoingRecord {
        topic: TOPIC.to_owned(),
        key: key.map(str::to_owned),
        payload: payload.as_bytes().to_vec(),
        headers: vec![("x-event-type".to_owned(), b"user.registered".to_vec())],
    }
}

#[tokio::test(start_paused = true)]
async fn a_record_is_written_with_its_key_value_and_headers() {
    let broker = Broker::start(&[TOPIC]);
    let publisher = KrafkaPublisher::on(broker.connector());

    bounded_test(publisher.publish(record(Some("user-1"), r#"{"id":"1"}"#)))
        .await
        .unwrap();

    let records = broker.fake.all_records(TOPIC).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].key.as_deref(), Some(b"user-1".as_slice()));
    assert_eq!(
        records[0].value.as_deref(),
        Some(br#"{"id":"1"}"#.as_slice())
    );
    assert_eq!(
        records[0].headers.get_str("x-event-type"),
        Some("user.registered")
    );
    drop(publisher);
}

#[tokio::test(start_paused = true)]
async fn a_record_without_a_key_is_written_without_one() {
    let broker = Broker::start(&[TOPIC]);
    let publisher = KrafkaPublisher::on(broker.connector());

    bounded_test(publisher.publish(record(None, "{}")))
        .await
        .unwrap();

    assert_eq!(broker.fake.all_records(TOPIC).unwrap()[0].key, None);
    drop(publisher);
}

#[tokio::test(start_paused = true)]
async fn one_producer_serves_every_call() {
    let broker = Broker::start(&[TOPIC]);
    let publisher = KrafkaPublisher::on(broker.connector());

    for index in 0..3 {
        bounded_test(publisher.publish(record(Some("k"), &index.to_string())))
            .await
            .unwrap();
    }

    assert_eq!(broker.fake.all_records(TOPIC).unwrap().len(), 3);
    assert!(broker.fake.request_count(ApiKey::ApiVersions) >= 1);
    drop(publisher);
}

#[tokio::test(start_paused = true)]
async fn a_broker_that_is_not_there_makes_the_publish_unavailable() {
    let publisher = KrafkaPublisher::new(KafkaSettings {
        bootstrap_servers: "127.0.0.1:1".to_owned(),
        ..settings(KafkaSecurity::Plaintext)
    });

    let outcome = bounded_test(publisher.publish(record(Some("k"), "{}"))).await;

    assert_eq!(outcome, Err(MessagingError::Unavailable));
    drop(publisher);
}

#[tokio::test(start_paused = true)]
async fn a_failed_call_drops_its_producer_and_the_next_call_connects_again() {
    let broker = Broker::start(&[TOPIC]);
    broker.fake.on_once(ApiKey::Produce, |_request| {
        Control::Error(ErrorCode::InvalidTopic)
    });
    let publisher = KrafkaPublisher::on(broker.connector());

    let first = bounded_test(publisher.publish(record(Some("k"), "a"))).await;
    assert!(publisher.producer.lock().await.is_none());
    let second = bounded_test(publisher.publish(record(Some("k"), "b"))).await;

    assert_eq!(first, Err(MessagingError::Unavailable));
    assert_eq!(second, Ok(()));
    assert!(publisher.producer.lock().await.is_some());
    drop(publisher);
}

#[test]
fn the_debug_output_names_the_publisher_and_nothing_else() {
    let publisher = KrafkaPublisher::new(settings(KafkaSecurity::Plaintext));

    assert_eq!(format!("{publisher:?}"), "KrafkaPublisher { .. }");
    drop(publisher);
}

#[tokio::test(start_paused = true)]
async fn forgetting_a_producer_that_was_replaced_keeps_the_new_one() {
    let broker = Broker::start(&[TOPIC]);
    let publisher = KrafkaPublisher::on(broker.connector());
    let first = bounded_test(publisher.producer()).await.unwrap();
    publisher.forget(Some(Arc::clone(&first))).await;
    let second = bounded_test(publisher.producer()).await.unwrap();

    publisher.forget(Some(Arc::clone(&first))).await;

    assert!(Arc::ptr_eq(
        publisher.producer.lock().await.as_ref().unwrap(),
        &second
    ));
    drop((first, second, publisher));
}

#[tokio::test(start_paused = true)]
async fn the_producer_is_idempotent_acknowledged_by_all_and_bounded_by_the_request_timeout() {
    let broker = Broker::start(&[TOPIC]);
    let kafka = broker.connector().connect().await.unwrap();

    let text = format!("{:?}", configure(kafka.producer(), Duration::from_secs(7)));
    for setting in [
        "acks: All",
        "idempotent: true",
        "linger: 0ns",
        "delivery_timeout: 7s",
        "max_block: 7s",
        "metrics_push: false",
    ] {
        assert!(text.contains(setting), "{setting} is missing from {text}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_acknowledged_record_shows_that_the_broker_answers() {
    let broker = Broker::start(&[TOPIC]);
    let state = Arc::new(BrokerState::new(Duration::from_secs(60)));
    let publisher = KrafkaPublisher::on(broker.connector()).noting(Arc::clone(&state));
    let before = state.check();

    bounded_test(publisher.publish(record(None, "{}")))
        .await
        .unwrap();
    drop(publisher);

    assert_eq!(before, Err(MessagingError::Unavailable));
    assert_eq!(state.check(), Ok(()));
}
