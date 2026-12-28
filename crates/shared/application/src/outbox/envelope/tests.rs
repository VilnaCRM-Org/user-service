use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rstest::rstest;
use serde_json::{Value, json};
use shared_domain::port::messaging::RECORD_MAX_BYTES;
use shared_domain::{DomainEvent, Uuid};

use super::{EnvelopeError, event_message};

#[derive(Debug)]
pub(super) struct Happened {
    name: &'static str,
    at: SystemTime,
}

impl DomainEvent for Happened {
    fn event_id(&self) -> Uuid {
        Uuid::parse("0194f3c2-7b1e-7c3a-9d52-4a1f6e8b2c10").unwrap()
    }

    fn aggregate_id(&self) -> Uuid {
        Uuid::parse("8f14e45f-ceea-467f-a8f4-3d1b5c4e1a2b").unwrap()
    }

    fn occurred_at(&self) -> SystemTime {
        self.at
    }

    fn event_name(&self) -> &'static str {
        self.name
    }
}

pub(super) fn happened(name: &'static str) -> Happened {
    Happened {
        name,
        at: UNIX_EPOCH
            .checked_add(Duration::from_secs(1_700_000_000))
            .unwrap(),
    }
}

#[test]
fn the_envelope_holds_the_four_members_and_the_key_is_the_aggregate() {
    let message = event_message(
        "topic",
        &happened("thing.created"),
        &json!({"id": "x"}),
        Some("00-trace".to_owned()),
    )
    .unwrap();

    assert_eq!(
        serde_json::from_str::<Value>(&message.payload).unwrap(),
        json!({
            "id": "0194f3c2-7b1e-7c3a-9d52-4a1f6e8b2c10",
            "type": "thing.created",
            "occurredAt": "2023-11-14T22:13:20Z",
            "data": {"id": "x"},
        })
    );
    let aggregate = happened("thing.created").aggregate_id();
    assert_eq!(message.key, aggregate.to_string());
    assert_eq!(message.event_type, "thing.created");
    assert_eq!(message.topic, "topic");
    assert_eq!(message.trace_parent.as_deref(), Some("00-trace"));
}

#[rstest]
#[case::upper_case("Thing.created")]
#[case::trailing_separator("thing.")]
#[case::leading_digit("1thing")]
#[case::empty("")]
fn a_bad_type_is_refused(#[case] name: &'static str) {
    let result = event_message("t", &happened(name), &json!({}), None);

    assert_eq!(result, Err(EnvelopeError::InvalidType));
}

#[rstest]
#[case::top(json!({"Email": "a@b"}))]
#[case::nested(json!({"a": {"refreshToken": "x"}}))]
#[case::in_array(json!({"a": [{"password": "x"}]}))]
fn a_secret_member_is_refused(#[case] data: Value) {
    let result = event_message("t", &happened("thing.created"), &data, None);

    assert_eq!(result, Err(EnvelopeError::ForbiddenMember));
}

#[rstest]
#[case::null(json!(null))]
#[case::text(json!("s"))]
#[case::array(json!([{"a": 1}]))]
fn data_that_is_no_object_is_refused(#[case] data: Value) {
    let result = event_message("t", &happened("thing.created"), &data, None);

    assert_eq!(result, Err(EnvelopeError::DataNotAnObject));
}

#[test]
fn scalars_and_arrays_of_scalars_are_fine() {
    let data = json!({"a": [1, true, null, "s"]});

    assert!(event_message("t", &happened("thing.created"), &data, None).is_ok());
}

#[test]
fn a_time_before_1970_or_after_9999_is_refused() {
    let mut early = happened("thing.created");
    early.at = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();
    let mut late = happened("thing.created");
    late.at = UNIX_EPOCH
        .checked_add(Duration::from_hours(70_389_528))
        .unwrap();

    for event in [early, late] {
        let result = event_message("t", &event, &json!({}), None);
        assert_eq!(result, Err(EnvelopeError::Time));
    }
}

#[test]
fn an_event_of_exactly_the_limit_is_built_and_one_byte_more_is_refused() {
    let event = happened("thing.created");
    let trace = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    let build = |length: usize| {
        event_message(
            "t",
            &event,
            &json!({"blob": "x".repeat(length)}),
            Some(trace.to_owned()),
        )
    };
    let empty = build(0).unwrap().payload.len() + trace.len();
    let room = RECORD_MAX_BYTES - empty;

    let exact = build(room).unwrap();

    assert_eq!(exact.payload.len() + trace.len(), RECORD_MAX_BYTES);
    assert!(matches!(build(room + 1), Err(EnvelopeError::TooLarge(_))));
}
