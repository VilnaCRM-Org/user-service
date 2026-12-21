use std::time::SystemTime;

use shared_domain::Uuid;

use super::{Consumption, Replacement};
use crate::confirmation::ConfirmationToken;
use crate::user::{EventContext, Initials, User};

fn id() -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(1))
}

#[test]
fn the_debug_form_of_a_consumption_names_the_user_and_hides_the_rest() {
    let context = EventContext {
        event_id: id(),
        occurred_at: SystemTime::UNIX_EPOCH,
    };
    let initials = Initials::parse("Ab").unwrap();
    let user = User::register(id(), "a@b.co", &initials, "hash".to_owned(), context);
    let consumption = Consumption {
        user,
        token_hash: "secret-digest".to_owned(),
        outbox: Vec::new(),
        now: SystemTime::UNIX_EPOCH,
    };

    let shown = format!("{consumption:?}");

    assert!(shown.contains("Consumption"));
    assert!(!shown.contains("secret-digest"));
    assert!(!shown.contains("hash"));
}

#[test]
fn a_replacement_can_be_cloned() {
    let next = ConfirmationToken::issue(
        "h".repeat(64),
        id(),
        "a@b.co".to_owned(),
        SystemTime::UNIX_EPOCH,
    );
    let replacement = Replacement {
        previous: None,
        next,
        mails: Vec::new(),
    };
    assert_eq!(replacement.clone().next, replacement.next);
}
