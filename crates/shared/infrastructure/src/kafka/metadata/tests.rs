//! The metadata check against the in-memory broker of the client.

use krafka::testing::ApiKey;

use super::*;
use crate::kafka::KafkaSecurity;
use crate::kafka::tests::{Broker, TOPIC, bounded_test, settings};

fn on(broker: &Broker) -> KrafkaMetadata {
    let fake = std::sync::Arc::clone(&broker.fake);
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

    assert_eq!(outcome, Err(MessagingError::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn every_call_asks_again() {
    let broker = Broker::start(&[TOPIC]);
    let metadata = on(&broker);

    bounded_test(metadata.fetch()).await.unwrap();
    let after_first = broker.fake.request_count(ApiKey::Metadata);
    bounded_test(metadata.fetch()).await.unwrap();

    assert!(broker.fake.request_count(ApiKey::Metadata) > after_first);
}

#[test]
fn the_debug_output_names_the_check_and_nothing_else() {
    let metadata = KrafkaMetadata::new(settings(KafkaSecurity::Plaintext));

    assert_eq!(format!("{metadata:?}"), "KrafkaMetadata { .. }");
}
