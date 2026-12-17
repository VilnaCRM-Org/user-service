use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{DomainEvent, Uuid};

use super::{PasswordResetConfirmed, PasswordResetEmailSent, PasswordResetRequested};

fn id(value: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(value))
}

fn at() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(5))
        .unwrap()
}

#[rstest]
#[case::confirmed(
    &PasswordResetConfirmed { event_id: id(1), occurred_at: at(), user_id: id(2) },
    "user.password_reset_confirmed"
)]
#[case::requested(
    &PasswordResetRequested { event_id: id(1), occurred_at: at(), user_id: id(2) },
    "user.password_reset_requested"
)]
#[case::email_sent(
    &PasswordResetEmailSent { event_id: id(1), occurred_at: at(), user_id: id(2) },
    "user.password_reset_email_sent"
)]
fn an_event_has_the_php_name_the_user_as_aggregate_and_its_own_identity(
    #[case] event: &dyn DomainEvent,
    #[case] name: &str,
) {
    assert_eq!(event.event_type(), name);
    assert_eq!(event.event_id(), id(1));
    assert_eq!(event.aggregate_id(), id(2));
    assert_eq!(event.occurred_at(), at());
    assert_eq!(event.metadata().event_type, name);
}

#[test]
fn the_type_names_are_constants() {
    assert_eq!(
        PasswordResetRequested::EVENT_TYPE,
        "user.password_reset_requested"
    );
    assert_eq!(
        PasswordResetEmailSent::EVENT_TYPE,
        "user.password_reset_email_sent"
    );
}
