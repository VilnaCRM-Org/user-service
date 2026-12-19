use std::error::Error as _;

use user_domain::user::UserRepositoryError;

use super::UserReadError;

#[test]
fn an_unavailable_store_keeps_its_cause() {
    let error = UserReadError::Unavailable(UserRepositoryError::Unavailable);

    assert_eq!(error.to_string(), "the user store is unavailable");
    assert_eq!(
        error.source().map(ToString::to_string).as_deref(),
        Some("the user store is unavailable")
    );
}

#[test]
fn the_other_errors_say_what_failed() {
    assert_eq!(UserReadError::NotFound.to_string(), "user not found");
    assert_eq!(UserReadError::Forbidden.to_string(), "access denied");
}
