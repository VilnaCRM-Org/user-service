use user_domain::user::{User, UserRepository as _, UserRepositoryError};

use super::{InMemoryUsers, record};
use crate::block_on;

const ID: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

#[test]
fn a_stored_user_is_found_by_id_and_by_address() {
    let users = InMemoryUsers::new().with(record(ID, "Owner@Example.com"));

    assert!(block_on(users.find_by_id(ID)).unwrap().is_some());
    assert!(block_on(users.find_by_id("aaaaaa")).unwrap().is_none());
    assert!(
        block_on(users.find_by_email("Owner@Example.com"))
            .unwrap()
            .is_some()
    );
    assert!(
        block_on(users.find_by_email("owner@example.com"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        block_on(users.find_by_email_case_insensitive(" OWNER@example.com "))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        block_on(users.find_by_emails(&["owner@EXAMPLE.com".to_owned()]))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_save_reports_the_previous_address_and_refuses_a_taken_one() {
    let users = InMemoryUsers::new()
        .with(record(ID, "a@example.com"))
        .with(record(OTHER, "b@example.com"));
    let mut changed = record(ID, "c@example.com");
    changed.initials = "CD".to_owned();

    let saved = block_on(users.save(&User::restore(changed))).unwrap();
    let taken = block_on(users.save(&User::restore(record(ID, "B@example.com"))));

    assert_eq!(saved.previous_email.as_deref(), Some("a@example.com"));
    assert_eq!(
        taken,
        Err(UserRepositoryError::DuplicateEmail {
            email: "B@example.com".to_owned()
        })
    );
}

#[test]
fn a_deleted_user_is_gone() {
    let users = InMemoryUsers::new().with(record(ID, "a@example.com"));
    let user = block_on(users.find_by_id(ID)).unwrap().unwrap();

    block_on(users.delete(&user)).unwrap();

    assert!(block_on(users.find_by_id(ID)).unwrap().is_none());
}

#[test]
fn a_failing_repository_is_unavailable_everywhere() {
    let users = InMemoryUsers::failing();
    let user = User::restore(record(ID, "a@example.com"));

    assert_eq!(
        block_on(users.find_by_id(ID)).unwrap_err(),
        UserRepositoryError::Unavailable
    );
    assert!(block_on(users.find_by_email("a")).is_err());
    assert!(block_on(users.find_by_email_case_insensitive("a")).is_err());
    assert!(block_on(users.find_by_emails(&[])).is_err());
    assert!(block_on(users.save(&user)).is_err());
    assert!(block_on(users.delete(&user)).is_err());
}

#[test]
fn a_record_with_a_malformed_id_gets_the_nil_id() {
    assert_eq!(
        record("nope", "a@example.com").id.as_uuid(),
        uuid::Uuid::nil()
    );
}
