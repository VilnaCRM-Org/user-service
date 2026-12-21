use std::time::{Duration, SystemTime};

use super::{DomainEvent, EventMetadata};
use crate::value_object::uuid::Uuid;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

#[derive(Debug)]
struct Sample {
    id: u128,
    kind: &'static str,
    at: u64,
}

impl DomainEvent for Sample {
    fn event_id(&self) -> Uuid {
        Uuid::from_uuid(uuid::Uuid::from_u128(self.id))
    }

    fn aggregate_id(&self) -> Uuid {
        Uuid::from_uuid(uuid::Uuid::from_u128(1))
    }

    fn occurred_at(&self) -> SystemTime {
        at(self.at)
    }

    fn event_type(&self) -> &'static str {
        self.kind
    }
}

#[test]
fn an_event_carries_its_id_type_and_time() {
    let event = Sample {
        id: 7,
        kind: "user.registered",
        at: 60,
    };

    assert_eq!(
        event.metadata(),
        EventMetadata {
            event_id: Uuid::from_uuid(uuid::Uuid::from_u128(7)),
            event_type: "user.registered",
            occurred_at: at(60),
        }
    );
}

#[test]
fn two_events_of_one_command_may_share_an_id_and_differ_in_type() {
    let first = Sample {
        id: 7,
        kind: "user.email_changed",
        at: 60,
    }
    .metadata();
    let second = Sample {
        id: 7,
        kind: "user.email_confirmed",
        at: 60,
    }
    .metadata();

    assert_eq!(first.event_id, second.event_id);
    assert_ne!(first.event_type, second.event_type);
    assert_ne!(first, second);
}
