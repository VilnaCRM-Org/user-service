//! The metadata check against the in-memory broker of the client.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use krafka::testing::{ApiKey, Control};

use super::*;
use crate::kafka::KafkaSecurity;
use crate::kafka::tests::{Broker, TOPIC, bounded_test, settings};

fn on(broker: &Broker) -> KrafkaMetadata {
    let fake = Arc::clone(&broker.fake);
    KrafkaMetadata::with_builder(settings(KafkaSecurity::Plaintext), move || fake.kafka())
}

#[tokio::test(start_paused = true)]
async fn a_cluster_that_answers_passes() {
    let broker = Broker::start(&[TOPIC]);

    let outcome = bounded_test(on(&broker).fetch()).await;

    assert_eq!(outcome, Ok(()));
    assert!(broker.fake.request_count(ApiKey::Metadata) >= 1);
}

#[tokio::test(start_paused = true)]
async fn a_cluster_that_is_not_there_is_unavailable() {
    let metadata = KrafkaMetadata::new(KafkaSettings {
        bootstrap_servers: "127.0.0.1:1".to_owned(),
        ..settings(KafkaSecurity::Plaintext)
    });

    let outcome = bounded_test(metadata.fetch()).await;

    drop(metadata);
    assert_eq!(outcome, Err(MessagingError::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn a_call_after_the_lifetime_of_an_answer_asks_again() {
    let broker = Broker::start(&[TOPIC]);
    let metadata = on(&broker);

    bounded_test(metadata.fetch()).await.unwrap();
    let after_first = broker.fake.request_count(ApiKey::Metadata);
    tokio::time::advance(ANSWER_LIFETIME).await;
    bounded_test(metadata.fetch()).await.unwrap();

    drop(metadata);
    assert!(broker.fake.request_count(ApiKey::Metadata) > after_first);
}

fn counting(broker: &Broker) -> (KrafkaMetadata, Arc<AtomicUsize>) {
    let fake = Arc::clone(&broker.fake);
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&connections);
    let metadata = KrafkaMetadata::with_builder(settings(KafkaSecurity::Plaintext), move || {
        counter.fetch_add(1, Ordering::SeqCst);
        fake.kafka()
    });
    (metadata, connections)
}

#[tokio::test(start_paused = true)]
async fn calls_inside_the_lifetime_of_an_answer_ask_the_brokers_once() {
    let broker = Broker::start(&[TOPIC]);
    let metadata = on(&broker);

    bounded_test(metadata.fetch()).await.unwrap();
    let after_first = broker.fake.request_count(ApiKey::Metadata);
    for _ in 0..5 {
        bounded_test(metadata.fetch()).await.unwrap();
    }

    assert_eq!(broker.fake.request_count(ApiKey::Metadata), after_first);
    drop(metadata);
}

#[tokio::test(start_paused = true)]
async fn the_connection_is_made_once_and_kept() {
    let broker = Broker::start(&[TOPIC]);
    let (metadata, connections) = counting(&broker);

    for _ in 0..3 {
        bounded_test(metadata.fetch()).await.unwrap();
        tokio::time::advance(ANSWER_LIFETIME).await;
    }

    assert_eq!(connections.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_call_lets_the_connection_go_and_the_next_call_connects_anew() {
    let broker = Broker::start(&[TOPIC]);
    let (metadata, connections) = counting(&broker);
    bounded_test(metadata.fetch()).await.unwrap();
    tokio::time::advance(ANSWER_LIFETIME).await;
    broker
        .fake
        .on(ApiKey::Metadata, |_request| Control::Silence);

    let failed = bounded_test(metadata.fetch()).await;
    broker.fake.clear_faults();
    let recovered = bounded_test(metadata.fetch()).await;

    assert_eq!(failed, Err(MessagingError::Unavailable));
    assert_eq!(recovered, Ok(()));
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    drop(metadata);
}

#[test]
fn the_debug_output_names_the_check_and_nothing_else() {
    let metadata = KrafkaMetadata::new(settings(KafkaSecurity::Plaintext));

    let shown = format!("{metadata:?}");
    drop(metadata);
    assert_eq!(shown, "KrafkaMetadata { .. }");
}
