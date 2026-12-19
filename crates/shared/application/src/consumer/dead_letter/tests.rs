use rstest::rstest;

use super::*;
use crate::consumer::fakes::{EVENT_ID, envelope, record};

fn header<'a>(record: &'a OutgoingRecord, name: &str) -> Option<&'a str> {
    record
        .headers
        .iter()
        .find(|(header, _)| header == name)
        .and_then(|(_, value)| std::str::from_utf8(value).ok())
}

#[rstest]
#[case("user.events.v1", "user.events.v1")]
#[case("user.events.v1.retry", "user.events.v1")]
#[case("user.events.v1.dlq", "user.events.v1")]
fn the_base_topic_drops_the_suffix(#[case] topic: &str, #[case] expected: &str) {
    assert_eq!(base_topic(topic), expected);
    assert_eq!(retry_topic(topic), format!("{expected}.retry"));
    assert_eq!(dead_letter_topic(topic), format!("{expected}.dlq"));
}

#[rstest]
#[case::absent(&[], 0)]
#[case::number(&[("x-attempts", "2")], 2)]
#[case::garbage(&[("x-attempts", "two")], 0)]
fn the_attempts_come_from_the_header(#[case] headers: &[(&str, &str)], #[case] expected: u32) {
    assert_eq!(attempts_of(&record(Vec::new(), headers)), expected);
}

#[test]
fn a_retry_keeps_the_message_and_counts_the_attempt() {
    let incoming = record(
        envelope(EVENT_ID, "user.registered"),
        &[
            ("x-event-id", EVENT_ID),
            ("x-event-type", "user.registered"),
            ("x-attempts", "1"),
        ],
    );

    let retry = retry_record(&incoming, 2);

    assert_eq!(retry.topic, "user.events.v1.retry");
    assert_eq!(retry.key.as_deref(), Some("user-1"));
    assert_eq!(retry.payload, incoming.payload);
    assert_eq!(header(&retry, "x-event-id"), Some(EVENT_ID));
    assert_eq!(header(&retry, "x-event-type"), Some("user.registered"));
    assert_eq!(header(&retry, "x-attempts"), Some("2"));
    assert_eq!(header(&retry, "x-original-topic"), Some("user.events.v1"));
    assert_eq!(
        retry
            .headers
            .iter()
            .filter(|(name, _)| name == "x-attempts")
            .count(),
        1
    );
}

#[test]
fn a_retry_of_a_retry_goes_back_to_the_retry_topic_of_the_original() {
    let mut incoming = record(Vec::new(), &[("x-original-topic", "user.events.v1")]);
    incoming.topic = "user.events.v1.retry".to_owned();

    assert_eq!(retry_record(&incoming, 2).topic, "user.events.v1.retry");
}

#[test]
fn a_dead_letter_carries_the_class_the_scrubbed_message_and_the_attempts() {
    let incoming = record(
        envelope(EVENT_ID, "user.registered"),
        &[
            ("x-event-id", EVENT_ID),
            ("x-event-type", "user.registered"),
            ("x-attempts", "1"),
        ],
    );

    let parked = dead_letter_record(&incoming, 3, "transient", "smtp failed for ana@example.com");

    assert_eq!(parked.topic, "user.events.v1.dlq");
    assert_eq!(header(&parked, "x-error-class"), Some("transient"));
    assert_eq!(
        header(&parked, "x-error-message"),
        Some("smtp failed for [redacted]")
    );
    assert_eq!(header(&parked, "x-attempts"), Some("3"));
    assert_eq!(header(&parked, "x-event-id"), Some(EVENT_ID));
    assert_eq!(header(&parked, "x-event-type"), Some("user.registered"));
    assert_eq!(header(&parked, "x-original-topic"), Some("user.events.v1"));
    assert_eq!(parked.payload, incoming.payload);
}

#[test]
fn a_redriven_dead_letter_goes_back_with_its_identity_and_no_failure_headers() {
    let mut parked = record(
        envelope(EVENT_ID, "user.registered"),
        &[
            ("x-event-id", EVENT_ID),
            ("x-event-type", "user.registered"),
            ("x-attempts", "3"),
            ("x-error-class", "transient"),
            ("x-error-message", "down"),
            ("x-original-topic", "user.events.v1"),
        ],
    );
    parked.topic = "user.events.v1.dlq".to_owned();

    let again = redriven_record(&parked);

    assert_eq!(again.topic, "user.events.v1");
    assert_eq!(again.key.as_deref(), Some("user-1"));
    assert_eq!(again.payload, parked.payload);
    assert_eq!(
        again.headers,
        vec![
            ("x-event-id".to_owned(), EVENT_ID.as_bytes().to_vec()),
            ("x-event-type".to_owned(), b"user.registered".to_vec()),
        ]
    );
}

#[test]
fn a_dead_letter_without_the_original_topic_goes_back_to_the_base_of_its_own() {
    let mut parked = record(Vec::new(), &[]);
    parked.topic = "user.events.v1.dlq".to_owned();

    assert_eq!(redriven_record(&parked).topic, "user.events.v1");
}

#[rstest]
#[case::plain("connection reset by peer", "connection reset by peer")]
#[case::email("failed for ana@example.com now", "failed for [redacted] now")]
#[case::named_token("sent token=abc123 ok", "sent [redacted] ok")]
#[case::named_password("password:hunter2", "[redacted]")]
#[case::bearer("authorization=Bearer", "[redacted]")]
#[case::long_token("got abcdefghijklmnopqrstuvwxyz0123456789 back", "got [redacted] back")]
#[case::name_without_a_pair_is_kept("the key was lost", "the key was lost")]
#[case::pair_without_a_secret_name_is_kept("mode=fast", "mode=fast")]
#[case::uuid_is_kept(EVENT_ID, EVENT_ID)]
#[case::spaces_collapse("a   b\n c", "a b c")]
#[case::controls_dropped("a\u{7}b", "ab")]
fn the_message_is_scrubbed(#[case] message: &str, #[case] expected: &str) {
    assert_eq!(scrub(message), expected);
}

#[test]
fn the_message_is_cut_to_the_limit() {
    let long = "word ".repeat(100);

    assert_eq!(scrub(&long).chars().count(), 200);
}
