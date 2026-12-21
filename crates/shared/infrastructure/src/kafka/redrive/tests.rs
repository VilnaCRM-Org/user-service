use std::time::Duration;

use shared_domain::port::consumption::MessageSource as _;
use shared_domain::port::messaging::{MessagePublisher as _, OutgoingRecord};

use super::*;
use crate::kafka::KrafkaPublisher;
use crate::kafka::tests::{Broker, bounded_test, settings};
use crate::kafka::{Connector, KafkaSecurity};

const DLQ: &str = "user.events.v1.dlq";

#[tokio::test(start_paused = true)]
async fn the_source_reads_the_dead_letter_topic_with_its_headers() {
    let broker = Broker::start(&[DLQ]);
    let publisher = KrafkaPublisher::on(broker.connector());
    publisher
        .publish(OutgoingRecord {
            topic: DLQ.to_owned(),
            key: None,
            payload: b"dead".to_vec(),
            headers: vec![("x-error-class".to_owned(), b"transient".to_vec())],
        })
        .await
        .unwrap();
    drop(publisher);
    let fake = std::sync::Arc::clone(&broker.fake);
    let connector =
        Connector::with_builder(settings(KafkaSecurity::Plaintext), move || fake.kafka());
    let source = KrafkaSource::on(connector, source_config("user-service.redrive", DLQ));

    let mut records = Vec::new();
    for _ in 0..20 {
        records.extend(
            bounded_test(source.poll(Duration::from_secs(1)))
                .await
                .unwrap(),
        );
        if !records.is_empty() {
            break;
        }
    }

    assert_eq!(records.len(), 1);
    assert_eq!(records[0].topic, DLQ);
    assert_eq!(records[0].header_text("x-error-class"), Some("transient"));
    drop(source);
}

#[test]
fn the_source_has_a_group_of_its_own_and_one_topic() {
    let config = source_config("g.redrive", DLQ);

    assert_eq!(config.group, "g.redrive");
    assert_eq!(config.topics, vec![DLQ.to_owned()]);
    assert_eq!(config.max_records, MAX_RECORDS);
}

#[test]
fn a_source_is_built_without_connecting() {
    let source = dead_letter_source(settings(KafkaSecurity::Plaintext), "g.redrive", DLQ);

    assert!(format!("{source:?}").contains("g.redrive"));
    drop(source);
}
