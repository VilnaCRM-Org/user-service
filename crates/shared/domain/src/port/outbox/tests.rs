use super::{OutboxMessage, OutboxStoreError, RelayReport};
use crate::port::messaging::RECORD_MAX_BYTES;
use crate::value_object::uuid::Uuid;

fn message(trace_parent: Option<&str>) -> OutboxMessage {
    OutboxMessage {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
        topic: "service.events.v1".to_owned(),
        key: "aggregate".to_owned(),
        event_type: "thing.created".to_owned(),
        payload: "{}".to_owned(),
        trace_parent: trace_parent.map(str::to_owned),
    }
}

fn names(headers: &[(String, Vec<u8>)]) -> Vec<&str> {
    headers.iter().map(|(name, _)| name.as_str()).collect()
}

#[test]
fn the_record_carries_the_key_the_payload_and_the_identity_headers() {
    let record = message(None).into_record();

    assert_eq!(record.topic, "service.events.v1");
    assert_eq!(record.key.as_deref(), Some("aggregate"));
    assert_eq!(record.payload, b"{}");
    assert_eq!(
        names(&record.headers),
        ["x-event-id", "x-event-type", "content-type"]
    );
    assert_eq!(record.headers[1].1, b"thing.created");
    assert_eq!(record.headers[2].1, b"application/json");
}

#[test]
fn a_trace_context_becomes_the_traceparent_header() {
    let record = message(Some("00-trace")).into_record();

    assert_eq!(
        record.headers.last().unwrap(),
        &("traceparent".to_owned(), b"00-trace".to_vec())
    );
}

#[test]
fn the_size_of_a_message_counts_its_trace_context() {
    let mut big = message(Some("abcd"));
    big.payload = "x".repeat(RECORD_MAX_BYTES - 4);
    assert!(big.check_size().is_ok());

    big.payload.push('x');
    assert!(big.check_size().is_err());
}

#[test]
fn a_store_failure_names_the_outbox_and_no_detail() {
    assert_eq!(OutboxStoreError.to_string(), "the outbox store failed");
}

#[test]
fn an_idle_report_counts_nothing() {
    assert_eq!(RelayReport::IDLE.published, 0);
    assert_eq!(RelayReport::IDLE.failure, None);
}
