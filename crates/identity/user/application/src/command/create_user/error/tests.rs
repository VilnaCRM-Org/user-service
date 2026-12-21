use shared_application::outbox::EnvelopeError;
use user_domain::credential::HashingFailed;
use user_domain::user::UserRepositoryError;

use super::CreateUserError;

#[test]
fn a_duplicate_address_keeps_its_text_and_its_code() {
    let error = CreateUserError::from(UserRepositoryError::DuplicateEmail {
        email: "a@b.co".to_owned(),
    });
    assert_eq!(
        error,
        CreateUserError::DuplicateEmail {
            email: "a@b.co".to_owned()
        }
    );
    assert_eq!(error.to_string(), "Email \"a@b.co\" is already registered");
    assert_eq!(
        CreateUserError::DUPLICATE_EMAIL_CODE,
        "EMAIL_ALREADY_REGISTERED"
    );
    assert_eq!(
        CreateUserError::DUPLICATE_EMAIL_TEMPLATE,
        "email.not.unique"
    );
}

#[test]
fn an_unavailable_store_is_a_store_failure() {
    let error = CreateUserError::from(UserRepositoryError::Unavailable);
    assert_eq!(
        error,
        CreateUserError::Store(UserRepositoryError::Unavailable)
    );
    assert_eq!(error.to_string(), "the user store is unavailable");
}

#[test]
fn the_other_failures_say_what_failed() {
    let hashing = CreateUserError::Hashing(HashingFailed {
        reason: "x".to_owned(),
    });
    assert_eq!(hashing.to_string(), "the password could not be hashed");
    let event = CreateUserError::Event(EnvelopeError::InvalidType);
    assert_eq!(
        event.to_string(),
        "the event of the registration could not be written"
    );
}
