use std::sync::Arc;

use rstest::rstest;

use super::*;
use crate::consumer::fakes::{EVENT_ID, ScriptedHandler, envelope, record};

#[test]
fn an_envelope_is_decoded_into_its_identity() {
    let message =
        ConsumedMessage::decode(&record(envelope(EVENT_ID, "user.registered"), &[])).unwrap();

    assert_eq!(message.key.event_id.to_string(), EVENT_ID);
    assert_eq!(message.key.event_type, "user.registered");
    assert_eq!(message.topic, "user.events.v1");
    assert_eq!(message.envelope["data"], serde_json::json!({}));
}

#[rstest]
#[case::not_json(b"nope".to_vec(), DecodeError::NotAnObject)]
#[case::an_array(b"[1]".to_vec(), DecodeError::NotAnObject)]
#[case::no_id(br#"{"type":"a"}"#.to_vec(), DecodeError::InvalidId)]
#[case::id_not_text(br#"{"id":7,"type":"a"}"#.to_vec(), DecodeError::InvalidId)]
#[case::id_not_uuid(br#"{"id":"x","type":"a"}"#.to_vec(), DecodeError::InvalidId)]
#[case::no_type(
    format!(r#"{{"id":"{EVENT_ID}"}}"#).into_bytes(),
    DecodeError::MissingType
)]
#[case::type_not_text(
    format!(r#"{{"id":"{EVENT_ID}","type":3}}"#).into_bytes(),
    DecodeError::MissingType
)]
fn a_record_that_is_no_envelope_is_refused(
    #[case] payload: Vec<u8>,
    #[case] expected: DecodeError,
) {
    assert_eq!(
        ConsumedMessage::decode(&record(payload, &[])),
        Err(expected)
    );
}

#[test]
fn the_messages_of_decode_errors_name_no_payload() {
    assert_eq!(
        DecodeError::NotAnObject.to_string(),
        "the record is not a JSON object"
    );
    assert_eq!(
        DecodeError::InvalidId.to_string(),
        "the envelope has no valid id"
    );
    assert_eq!(
        DecodeError::MissingType.to_string(),
        "the envelope has no type"
    );
}

#[test]
fn a_handler_error_has_a_class_and_shows_its_message() {
    let transient = HandlerError::Transient("db down".to_owned());
    let permanent = HandlerError::Permanent("bad data".to_owned());

    assert_eq!(
        (transient.class(), transient.to_string()),
        ("transient", "db down".to_owned())
    );
    assert_eq!(
        (permanent.class(), permanent.to_string()),
        ("permanent", "bad data".to_owned())
    );
}

#[test]
fn the_registry_returns_the_handler_of_a_type() {
    let registry = HandlerRegistry::new();
    assert!(registry.is_empty());

    let registry = registry
        .with("user.registered", Arc::new(ScriptedHandler::default()))
        .with("user.registered", Arc::new(ScriptedHandler::default()));

    assert_eq!(registry.len(), 1);
    assert!(!registry.is_empty());
    let registry = registry.with("user.deleted", Arc::new(ScriptedHandler::default()));
    assert_eq!(registry.len(), 2);
    assert!(registry.get("user.registered").is_some());
    assert!(registry.get("user.unknown").is_none());
}
