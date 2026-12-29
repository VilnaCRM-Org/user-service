use std::time::SystemTime;

use shared_domain::Uuid;
use user_domain::confirmation::{ConfirmationToken, Registration, RegistrationStore as _};
use user_domain::user::{EventContext, Initials, User, UserRepositoryError};

use super::InMemoryRegistrations;
use crate::block_on;

fn registration(number: u128, email: &str) -> Registration {
    let id = Uuid::from_uuid(uuid::Uuid::from_u128(number));
    let context = EventContext {
        event_id: id,
        occurred_at: SystemTime::UNIX_EPOCH,
    };
    let initials = Initials::parse("Ab").unwrap();
    Registration {
        user: User::register(id, email, &initials, "hash".to_owned(), context),
        token: ConfirmationToken::issue(
            "h".repeat(64),
            id,
            email.to_owned(),
            SystemTime::UNIX_EPOCH,
        ),
        consent: None,
        outbox: Vec::new(),
        mails: Vec::new(),
    }
}

#[test]
fn a_batch_is_kept_in_order() {
    let store = InMemoryRegistrations::new();

    block_on(store.register_all(&[registration(1, "a@b.co"), registration(2, "c@d.co")])).unwrap();

    assert_eq!(store.emails(), ["a@b.co", "c@d.co"]);
}

#[test]
fn a_failing_store_refuses_a_batch() {
    let store = InMemoryRegistrations::failing();

    let error = block_on(store.register_all(&[registration(1, "a@b.co")])).unwrap_err();

    assert_eq!(error, UserRepositoryError::Unavailable.into());
    assert_eq!(store.emails(), Vec::<String>::new());
}
