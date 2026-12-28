use std::time::Duration;

use shared_domain::port::messaging::RECORD_MAX_BYTES;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::value_object::uuid::Uuid;
use test_support::log::LogRecorder;

use super::{AppendError, OutboxLease, column, log_lease_nearly_spent, settle_gave_up};

fn message(payload: String) -> OutboxMessage {
    OutboxMessage {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
        topic: "topic".to_owned(),
        key: "key".to_owned(),
        event_type: "thing.created".to_owned(),
        payload,
        trace_parent: None,
    }
}

#[test]
fn a_column_holds_the_value_of_each_message_in_order() {
    let messages = [message("a".to_owned()), message("b".to_owned())];

    assert_eq!(column(&messages, |m| m.payload.clone()), ["a", "b"]);
}

#[test]
fn a_size_refusal_and_a_database_failure_read_differently() {
    let big = message("x".repeat(RECORD_MAX_BYTES + 1));
    let too_large = AppendError::from(big.check_size().unwrap_err());
    let database = AppendError::from(sqlx::Error::PoolTimedOut);

    assert_eq!(
        too_large.to_string(),
        "the event is 65537 bytes, above the limit of 65536"
    );
    assert_eq!(database.to_string(), "the outbox rows could not be written");
}

#[test]
fn a_publish_has_to_end_before_the_lease_and_not_with_it() {
    let lease = OutboxLease::DEFAULT;

    assert!(lease.covers(Duration::from_millis(24_999)));
    assert!(!lease.covers(Duration::from_secs(25)));
}

#[test]
fn a_spent_lease_and_a_failed_marking_are_logged() {
    let (recorder, _guard) = LogRecorder::install();

    log_lease_nearly_spent();
    let outcome = settle_gave_up(&sqlx::Error::PoolTimedOut);

    assert_eq!(outcome, (0, true));
    let messages: Vec<String> = recorder
        .lines()
        .into_iter()
        .map(|line| line.message)
        .collect();
    assert_eq!(
        messages,
        [
            "the outbox lease is nearly spent; the rest of the batch is given back",
            "the outbox relay could not mark its rows twice"
        ]
    );
}
