use user_domain::user::UserRepositoryError;

use super::ConfirmUserError;

#[test]
fn a_store_error_becomes_the_store_variant() {
    let error = ConfirmUserError::from(UserRepositoryError::Unavailable);
    assert_eq!(
        error,
        ConfirmUserError::Store(UserRepositoryError::Unavailable)
    );
}

#[test]
fn the_codes_and_templates_are_the_php_ones() {
    assert_eq!(
        ConfirmUserError::TOKEN_NOT_FOUND_CODE,
        "CONFIRMATION_TOKEN_NOT_FOUND"
    );
    assert_eq!(
        ConfirmUserError::TOKEN_NOT_FOUND_TEMPLATE,
        "error.token-not-found"
    );
    assert_eq!(ConfirmUserError::USER_NOT_FOUND_CODE, "USER_NOT_FOUND");
    assert_eq!(
        ConfirmUserError::USER_NOT_FOUND_TEMPLATE,
        "error.user-not-found"
    );
}

#[test]
fn the_messages_are_the_php_ones() {
    assert_eq!(
        ConfirmUserError::TokenNotFound.to_string(),
        "Token not found"
    );
    assert_eq!(ConfirmUserError::UserNotFound.to_string(), "User not found");
}
