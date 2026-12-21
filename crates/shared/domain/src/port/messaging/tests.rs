use super::MessagingError;

#[test]
fn the_failures_of_the_broker_have_distinct_messages() {
    assert_eq!(
        MessagingError::Unavailable.to_string(),
        "the message broker is unavailable"
    );
    assert_eq!(
        MessagingError::Rejected.to_string(),
        "the message broker refused the record"
    );
}
