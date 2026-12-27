use super::{IncomingRecord, ProcessedStoreError};

fn record() -> IncomingRecord {
    IncomingRecord {
        topic: "user.events.v1".to_owned(),
        partition: 0,
        offset: 7,
        key: None,
        payload: Vec::new(),
        headers: vec![
            ("x-event-type".to_owned(), b"user.registered".to_vec()),
            ("x-event-type".to_owned(), b"second".to_vec()),
            ("binary".to_owned(), vec![0xff, 0xfe]),
        ],
        published_at: None,
    }
}

#[test]
fn the_first_header_of_a_name_wins() {
    assert_eq!(
        record().header("x-event-type"),
        Some(b"user.registered".as_slice())
    );
    assert_eq!(
        record().header_text("x-event-type"),
        Some("user.registered")
    );
}

#[test]
fn a_missing_header_is_none_and_a_binary_one_is_no_text() {
    assert_eq!(record().header("absent"), None);
    assert_eq!(record().header_text("binary"), None);
}

#[test]
fn a_store_failure_names_the_log_and_no_detail() {
    assert_eq!(
        ProcessedStoreError.to_string(),
        "the log of the processed messages failed"
    );
}
