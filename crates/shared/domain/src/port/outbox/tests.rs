use super::{OutboxStoreError, ReplayError};
use crate::port::messaging::MessagingError;

#[test]
fn a_store_failure_names_the_outbox_and_no_detail() {
    assert_eq!(OutboxStoreError.to_string(), "the outbox store failed");
}

#[test]
fn a_replay_failure_shows_the_message_of_its_cause() {
    assert_eq!(
        ReplayError::from(OutboxStoreError).to_string(),
        "the outbox store failed"
    );
    assert_eq!(
        ReplayError::from(MessagingError::Unavailable).to_string(),
        "the message broker is unavailable"
    );
}
