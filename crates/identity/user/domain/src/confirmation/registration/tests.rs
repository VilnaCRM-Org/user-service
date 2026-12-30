use std::time::SystemTime;

use shared_domain::Uuid;

use super::Registration;
use crate::confirmation::ConfirmationToken;
use crate::user::{EventContext, Initials, User};

#[test]
fn the_debug_form_names_the_user_and_hides_the_rest() {
    let id = Uuid::from_uuid(uuid::Uuid::from_u128(1));
    let context = EventContext {
        event_id: id,
        occurred_at: SystemTime::UNIX_EPOCH,
    };
    let initials = Initials::parse("Ab").unwrap();
    let user = User::register(id, "a@b.co", &initials, "hash".to_owned(), context);
    let token = ConfirmationToken::issue(
        "h".repeat(64),
        id,
        "a@b.co".to_owned(),
        SystemTime::UNIX_EPOCH,
    );
    let registration = Registration {
        user,
        consent: None,
        token,
        outbox: Vec::new(),
        mails: Vec::new(),
    };
    let text = format!("{registration:?}");
    assert!(text.starts_with("Registration"));
    assert!(!text.contains("a@b.co"));
}
