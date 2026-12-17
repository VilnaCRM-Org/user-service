use shared_domain::{Classified as _, ErrorClass};

use super::{SavedUser, UserRepositoryError};

#[test]
fn a_duplicate_address_is_a_conflict_that_names_the_address() {
    let error = UserRepositoryError::DuplicateEmail {
        email: "a@example.com".to_owned(),
    };

    assert_eq!(error.class(), ErrorClass::Conflict);
    assert_eq!(
        error.to_string(),
        "Email \"a@example.com\" is already registered"
    );
}

#[test]
fn an_unavailable_store_is_transient() {
    assert_eq!(
        UserRepositoryError::Unavailable.class(),
        ErrorClass::Transient
    );
    assert_eq!(
        UserRepositoryError::Unavailable.to_string(),
        "the user store is unavailable"
    );
}

#[test]
fn the_duplicate_error_keeps_the_php_code_and_template() {
    assert_eq!(
        UserRepositoryError::DUPLICATE_EMAIL_CODE,
        "EMAIL_ALREADY_REGISTERED"
    );
    assert_eq!(
        UserRepositoryError::DUPLICATE_EMAIL_TRANSLATION_TEMPLATE,
        "email.not.unique"
    );
}

#[test]
fn a_new_user_has_no_previous_address() {
    assert_eq!(SavedUser::default().previous_email, None);
}
