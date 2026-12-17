use std::time::{Duration, UNIX_EPOCH};

use rstest::rstest;
use serde_json::{Value, json};
use shared_domain::event::{DomainEvent, EventMetadata};
use shared_domain::value_object::uuid::Uuid;

use super::*;

const EVENT_ID: &str = "0192f3a0-7c00-7000-8000-000000000001";
const USER_ID: &str = "0192f3a0-7c00-7000-8000-0000000000aa";

/// 2026-11-14T10:00:00Z plus 250 ms: the milliseconds are dropped from the envelope.
fn moment() -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::new(1_794_650_400, 250_000_000))
        .unwrap()
}

#[derive(Debug)]
struct Registered {
    kind: &'static str,
}

impl DomainEvent for Registered {
    fn event_id(&self) -> Uuid {
        Uuid::parse(EVENT_ID).unwrap()
    }
    fn aggregate_id(&self) -> Uuid {
        Uuid::parse(USER_ID).unwrap()
    }
    fn occurred_at(&self) -> SystemTime {
        moment()
    }
    fn event_type(&self) -> &'static str {
        self.kind
    }
}

fn metadata() -> EventMetadata {
    Registered {
        kind: "user.registered",
    }
    .metadata()
}

#[test]
fn a_user_event_envelope_is_pinned_to_the_contract() {
    let message = user_event_message(
        "user.events.v1",
        &Registered {
            kind: "user.registered",
        },
        &json!({"userId": USER_ID}),
    )
    .unwrap();

    assert_eq!(
        message.payload,
        format!(
            r#"{{"id":"{EVENT_ID}","type":"user.registered","occurredAt":"2026-11-14T10:00:00Z","data":{{"userId":"{USER_ID}"}}}}"#
        )
    );
    assert_eq!(message.topic, "user.events.v1");
    assert_eq!(message.key, USER_ID);
    assert_eq!(message.id.to_string(), EVENT_ID);
    assert_eq!(message.event_type, "user.registered");
    assert_eq!(message.occurred_at, moment());
}

#[test]
fn a_notification_envelope_keeps_the_php_member_order_and_a_name_based_id() {
    let user = Uuid::parse(USER_ID).unwrap();

    let message = notification_message(
        "notifications",
        &metadata(),
        "user.account.name_changed",
        user,
        &json!({"code": "name_changed"}),
    )
    .unwrap();

    let id = notification_id(metadata().event_id, "user.account.name_changed");
    assert_eq!(
        message.payload,
        format!(
            r#"{{"id":"{id}","type":"user.account.name_changed","occurredAt":"2026-11-14T10:00:00Z","userId":"{USER_ID}","data":{{"code":"name_changed"}}}}"#
        )
    );
    assert_eq!(message.id, id);
    assert_eq!(message.key, USER_ID);
}

#[test]
fn the_notification_id_depends_on_the_event_id_and_the_type_and_is_a_version_5_uuid() {
    let event = metadata().event_id;

    let first = notification_id(event, "user.account.a");
    let again = notification_id(event, "user.account.a");
    let other = notification_id(event, "user.account.b");

    assert_eq!(first, again);
    assert_ne!(first, other);
    assert_eq!(first.as_uuid().get_version_num(), 5);
}

#[test]
fn a_notification_record_above_64_kib_is_rejected() {
    let big = "x".repeat(RECORD_MAX_BYTES);

    let error = notification_message(
        "notifications",
        &metadata(),
        "user.account.a",
        Uuid::parse(USER_ID).unwrap(),
        &json!({"code": big}),
    )
    .unwrap_err();

    assert!(matches!(
        error,
        EnvelopeError::TooLarge { limit: RECORD_MAX_BYTES, size } if size > RECORD_MAX_BYTES
    ));
    assert!(error.to_string().contains("above the limit of 65536"));
}

#[test]
fn a_notification_record_of_exactly_64_kib_is_accepted() {
    let base = notification_message(
        "notifications",
        &metadata(),
        "user.account.a",
        Uuid::parse(USER_ID).unwrap(),
        &json!({"code": ""}),
    )
    .unwrap();
    let fill = "y".repeat(RECORD_MAX_BYTES - base.payload.len());

    let message = notification_message(
        "notifications",
        &metadata(),
        "user.account.a",
        Uuid::parse(USER_ID).unwrap(),
        &json!({"code": fill}),
    )
    .unwrap();

    assert_eq!(message.payload.len(), RECORD_MAX_BYTES);
}

#[rstest]
#[case::email(json!({"email": "a@b.c"}))]
#[case::nested_token(json!({"params": {"resetToken": "x"}}))]
#[case::in_a_list(json!({"items": [{"Password": "x"}]}))]
#[case::secret(json!({"clientSecret": "x"}))]
fn data_that_names_an_email_a_token_a_password_or_a_secret_is_refused(#[case] data: Value) {
    let event = Registered {
        kind: "user.registered",
    };

    let error = user_event_message("user.events.v1", &event, &data).unwrap_err();

    assert_eq!(error, EnvelopeError::ForbiddenMember);
    assert_eq!(
        error.to_string(),
        "the data has a member that must never be published"
    );
}

#[test]
fn data_of_plain_values_is_accepted() {
    let event = Registered {
        kind: "user.registered",
    };
    let data = json!({"a": null, "b": true, "c": 1, "d": "s", "e": [1, {"f": 2}]});

    assert!(user_event_message("user.events.v1", &event, &data).is_ok());
}

#[rstest]
#[case::capital("User.registered")]
#[case::empty("")]
#[case::leading_digit("1user")]
#[case::double_separator("user..registered")]
#[case::trailing_separator("user.")]
#[case::space("user registered")]
fn an_event_type_outside_the_grammar_is_refused(#[case] kind: &'static str) {
    let event = Registered { kind };

    let error = user_event_message("user.events.v1", &event, &json!({})).unwrap_err();

    assert_eq!(error, EnvelopeError::InvalidType);
}

#[test]
fn an_event_type_of_129_characters_is_refused() {
    let kind: &'static str = Box::leak("a".repeat(129).into_boxed_str());

    let error = user_event_message("t", &Registered { kind }, &json!({})).unwrap_err();

    assert_eq!(error, EnvelopeError::InvalidType);
}

#[test]
fn the_longest_event_type_is_accepted() {
    let kind: &'static str = Box::leak("a".repeat(128).into_boxed_str());

    assert!(user_event_message("t", &Registered { kind }, &json!({})).is_ok());
}

#[test]
fn a_time_before_1970_or_after_9999_is_refused() {
    #[derive(Debug)]
    struct Timed(SystemTime);
    impl DomainEvent for Timed {
        fn event_id(&self) -> Uuid {
            Uuid::parse(EVENT_ID).unwrap()
        }
        fn aggregate_id(&self) -> Uuid {
            Uuid::parse(USER_ID).unwrap()
        }
        fn occurred_at(&self) -> SystemTime {
            self.0
        }
        fn event_type(&self) -> &'static str {
            "user.registered"
        }
    }
    let before = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();
    let after = UNIX_EPOCH
        .checked_add(Duration::from_hours(70_389_528))
        .unwrap();

    for time in [before, after] {
        let error = user_event_message("t", &Timed(time), &json!({})).unwrap_err();
        assert_eq!(error, EnvelopeError::Time);
    }
    assert_eq!(
        EnvelopeError::Time.to_string(),
        "the time of the event cannot be written"
    );
    assert_eq!(
        EnvelopeError::InvalidType.to_string(),
        "the event type is not valid"
    );
}
