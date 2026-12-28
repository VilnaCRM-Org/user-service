//! The Kafka adapters against a real broker.

use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::consumption::{IncomingRecord, MessageSource as _};
use shared_domain::port::messaging::{
    BrokerHealth as _, MessagePublisher as _, MessagingError, OutgoingRecord,
};
use shared_domain::port::sampling::ConsumerBacklogProbe as _;
use shared_infrastructure::kafka::backlog::{BacklogTarget, KrafkaBacklog};
use shared_infrastructure::kafka::{
    BrokerMonitor, BrokerState, KafkaSecurity, KafkaSettings, KrafkaPublisher, KrafkaSource,
    SaslCredentials, SaslMechanism, SourceConfig,
};

use crate::support::{self, unique};

fn record(topic: &str, key: &str, payload: &str) -> OutgoingRecord {
    OutgoingRecord {
        topic: topic.to_owned(),
        key: Some(key.to_owned()),
        payload: payload.as_bytes().to_vec(),
        headers: vec![("x-event-id".to_owned(), b"1".to_vec())],
    }
}

fn source(group: &str, topic: &str) -> KrafkaSource {
    KrafkaSource::new(
        support::kafka_settings(),
        SourceConfig {
            group: group.to_owned(),
            topics: vec![topic.to_owned()],
            max_records: 100,
        },
    )
}

/// Polls until `count` records arrived; a new group first has to get its partitions.
async fn read(source: &KrafkaSource, count: usize) -> Vec<IncomingRecord> {
    let mut read = Vec::new();
    // An empty poll takes half a second: the rounds bound the time as well.
    for _ in 0..90 {
        read.extend(source.poll(Duration::from_millis(500)).await.unwrap());
        if read.len() >= count {
            return read;
        }
    }
    panic!("only {} records arrived", read.len());
}

#[tokio::test]
async fn a_published_record_arrives_with_key_and_headers_and_a_commit_is_kept() {
    let topic = support::new_topic("round-trip").await;
    let group = unique("group");
    let publisher = KrafkaPublisher::new(support::kafka_settings());
    publisher
        .publish(record(&topic, "resource-1", "first"))
        .await
        .unwrap();
    publisher
        .publish(record(&topic, "resource-1", "second"))
        .await
        .unwrap();

    let reader = source(&group, &topic);
    let records = read(&reader, 2).await;
    reader.commit(&records).await.unwrap();
    reader.close().await;
    publisher
        .publish(record(&topic, "resource-1", "third"))
        .await
        .unwrap();
    let after = read(&source(&group, &topic), 1).await;

    assert_eq!(records[0].key.as_deref(), Some("resource-1"));
    assert_eq!(records[0].header("x-event-id"), Some(b"1".as_slice()));
    assert_eq!(records[0].partition, records[1].partition);
    assert_eq!(
        [records[0].payload.as_slice(), records[1].payload.as_slice()],
        [b"first".as_slice(), b"second".as_slice()]
    );
    assert_eq!(after[0].payload, b"third");
    drop((publisher, reader));
}

#[tokio::test]
async fn the_backlog_counts_uncommitted_records_and_dead_letters() {
    let topic = support::new_topic("lag").await;
    let dead = support::new_topic("lag-dlq").await;
    let publisher = KrafkaPublisher::new(support::kafka_settings());
    for payload in ["a", "b", "c"] {
        publisher
            .publish(record(&topic, "k", payload))
            .await
            .unwrap();
    }
    publisher.publish(record(&dead, "k", "d")).await.unwrap();
    let target = |group: &str, topic: &str| BacklogTarget {
        group: group.to_owned(),
        topics: vec![topic.to_owned()],
    };
    let backlog = KrafkaBacklog::new(
        support::kafka_settings(),
        target(&unique("group"), &topic),
        target(&unique("redrive"), &dead),
    );

    let measured = backlog.backlog().await;

    assert_eq!(measured.lag, Ok(3));
    assert_eq!(measured.dead_letters, Ok(1));
    drop((publisher, backlog));
}

#[tokio::test]
async fn a_broker_that_answers_makes_the_state_healthy_and_a_dead_one_does_not() {
    let healthy = Arc::new(BrokerState::new(Duration::from_secs(30)));
    let dead = Arc::new(BrokerState::new(Duration::from_secs(30)));
    let unreachable = KafkaSettings {
        bootstrap_servers: "127.0.0.1:1".to_owned(),
        ..support::kafka_settings()
    };

    BrokerMonitor::new(support::kafka_settings(), Arc::clone(&healthy))
        .refresh()
        .await;
    BrokerMonitor::new(unreachable, Arc::clone(&dead))
        .refresh()
        .await;

    assert_eq!(healthy.check(), Ok(()));
    assert_eq!(dead.check(), Err(MessagingError::Unavailable));
}

async fn publish_over_tls(settings: KafkaSettings) -> Result<(), MessagingError> {
    let topic = support::new_topic("tls").await;
    KrafkaPublisher::new(settings)
        .publish(record(&topic, "k", "v"))
        .await
}

#[tokio::test]
async fn scram_over_tls_with_the_private_ca_publishes() {
    assert_eq!(
        publish_over_tls(support::kafka_tls_settings()).await,
        Ok(())
    );
}

#[tokio::test]
async fn a_certificate_of_another_or_no_private_ca_is_refused() {
    let other = KafkaSettings {
        tls_ca_file: Some(support::env("KAFKA_TLS_OTHER_CA_FILE")),
        ..support::kafka_tls_settings()
    };
    let public_roots = KafkaSettings {
        tls_ca_file: None,
        ..support::kafka_tls_settings()
    };

    assert_eq!(
        publish_over_tls(other).await,
        Err(MessagingError::Unavailable)
    );
    assert_eq!(
        publish_over_tls(public_roots).await,
        Err(MessagingError::Unavailable)
    );
}

#[tokio::test]
async fn a_wrong_password_is_refused() {
    let settings = KafkaSettings {
        security: KafkaSecurity::SaslSsl(SaslCredentials {
            mechanism: SaslMechanism::ScramSha512,
            username: support::env("KAFKA_SASL_USERNAME"),
            password: "not-the-password".to_owned(),
        }),
        ..support::kafka_tls_settings()
    };

    assert_eq!(
        publish_over_tls(settings).await,
        Err(MessagingError::Unavailable)
    );
}
