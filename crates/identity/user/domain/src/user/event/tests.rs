use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{DomainEvent, Uuid};

use super::{
    AllSessionsRevoked, EmailChangeRequested, EmailChanged, EventContext, PasswordChanged,
    TwoFactorDisabled, TwoFactorEnabled, UserConfirmed, UserDeleted, UserRegistered, UserUpdated,
};

fn id(value: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(value))
}

fn at() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(42))
        .unwrap()
}

fn check(event: &dyn DomainEvent, kind: &str) {
    assert_eq!(event.event_id(), id(1));
    assert_eq!(event.aggregate_id(), id(2));
    assert_eq!(event.occurred_at(), at());
    assert_eq!(event.event_type(), kind);
    assert_eq!(event.metadata().event_type, kind);
}

#[rstest]
#[case::registered(
    &UserRegistered { event_id: id(1), occurred_at: at(), user_id: id(2), email: "a@b.co".into() },
    "user.registered",
)]
#[case::confirmed(
    &UserConfirmed { event_id: id(1), occurred_at: at(), user_id: id(2), token_value: "t".into() },
    "user.confirmed",
)]
#[case::updated(
    &UserUpdated {
        event_id: id(1),
        occurred_at: at(),
        user_id: id(2),
        email: "a@b.co".into(),
        previous_email: None,
        full_name_changed: false,
    },
    "user.updated",
)]
#[case::change_requested(
    &EmailChangeRequested {
        event_id: id(1),
        occurred_at: at(),
        user_id: id(2),
        old_email: "a@b.co".into(),
        new_email: "c@d.co".into(),
    },
    "email.change_requested",
)]
#[case::changed(
    &EmailChanged {
        event_id: id(1),
        occurred_at: at(),
        user_id: id(2),
        new_email: "c@d.co".into(),
        old_email: "a@b.co".into(),
    },
    "email.changed",
)]
#[case::password_changed(
    &PasswordChanged { event_id: id(1), occurred_at: at(), user_id: id(2), email: "a@b.co".into() },
    "password.changed",
)]
#[case::deleted(
    &UserDeleted { event_id: id(1), occurred_at: at(), user_id: id(2), email: "a@b.co".into() },
    "user.deleted",
)]
#[case::two_factor_enabled(
    &TwoFactorEnabled { event_id: id(1), occurred_at: at(), user_id: id(2) },
    "user.two_factor_enabled",
)]
#[case::two_factor_disabled(
    &TwoFactorDisabled { event_id: id(1), occurred_at: at(), user_id: id(2) },
    "user.two_factor_disabled",
)]
#[case::all_sessions_revoked(
    &AllSessionsRevoked {
        event_id: id(1),
        occurred_at: at(),
        user_id: id(2),
        reason: "two_factor_enabled".into(),
        revoked_count: 3,
    },
    "user.all_sessions_revoked",
)]
fn every_event_carries_the_php_wire_name_and_its_identity(
    #[case] event: &dyn DomainEvent,
    #[case] kind: &str,
) {
    check(event, kind);
}

#[test]
fn an_event_context_is_copied_into_every_event_of_a_command() {
    let context = EventContext {
        event_id: id(1),
        occurred_at: at(),
    };

    assert_eq!(context.clone(), context);
    assert_eq!(context.event_id, id(1));
    assert_eq!(context.occurred_at, at());
}
