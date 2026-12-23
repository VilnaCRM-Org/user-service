use std::sync::Arc;
use std::time::Duration;

use health_check_domain::{Dependency, HealthProbe as _};
use krafka::testing::FakeBroker;
use shared_infrastructure::kafka::{KafkaSecurity, KafkaSettings, KrafkaMetadata};

use super::KafkaProbe;

fn settings(bootstrap_servers: &str) -> KafkaSettings {
    KafkaSettings {
        bootstrap_servers: bootstrap_servers.to_owned(),
        client_id: "user-service".to_owned(),
        security: KafkaSecurity::Plaintext,
        ca_file: None,
        request_timeout: Duration::from_secs(3),
    }
}

#[tokio::test]
async fn a_cluster_that_answers_passes() {
    let broker = Arc::new(FakeBroker::start_in_memory(1));
    let fake = Arc::clone(&broker);
    let metadata = KrafkaMetadata::with_builder(settings("localhost:9092"), move || fake.kafka());

    KafkaProbe::new(Arc::new(metadata)).check().await.unwrap();
}

#[tokio::test]
async fn a_cluster_that_is_not_there_fails() {
    let metadata = KrafkaMetadata::new(settings("127.0.0.1:1"));

    let error = KafkaProbe::new(Arc::new(metadata))
        .check()
        .await
        .unwrap_err();

    assert_eq!(error.to_string(), "the message broker is unavailable");
}

#[test]
fn the_probe_stands_for_the_message_broker() {
    let metadata = KrafkaMetadata::new(settings("127.0.0.1:1"));

    assert_eq!(
        KafkaProbe::new(Arc::new(metadata)).dependency(),
        Dependency::MessageBroker
    );
}
