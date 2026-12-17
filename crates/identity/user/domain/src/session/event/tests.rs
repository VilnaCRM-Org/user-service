use std::time::{Duration, SystemTime};

use shared_domain::{DomainEvent as _, Uuid};

use super::AllSessionsRevoked;

fn id(value: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(value))
}

#[test]
fn the_event_has_the_php_name_the_user_as_aggregate_and_its_own_identity() {
    let at = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(9))
        .unwrap();
    let event = AllSessionsRevoked {
        event_id: id(1),
        occurred_at: at,
        user_id: id(2),
        reason: "password_reset".to_owned(),
        revoked_count: 3,
    };

    assert_eq!(AllSessionsRevoked::EVENT_TYPE, "user.all_sessions_revoked");
    assert_eq!(event.event_type(), "user.all_sessions_revoked");
    assert_eq!(event.event_id(), id(1));
    assert_eq!(event.aggregate_id(), id(2));
    assert_eq!(event.occurred_at(), at);
}
