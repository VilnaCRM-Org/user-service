use user_domain::credential::HashingFailed;
use user_domain::password_reset::{ConfirmationError, TokenRefusal};
use user_domain::user::UserRepositoryError;

use super::ConfirmPasswordResetError;

#[test]
fn the_messages_are_the_php_ones() {
    assert_eq!(
        ConfirmPasswordResetError::Token(TokenRefusal::NotFound).to_string(),
        "Password reset token not found"
    );
    assert_eq!(
        ConfirmPasswordResetError::Token(TokenRefusal::Expired).to_string(),
        "Password reset token has expired"
    );
    assert_eq!(
        ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed).to_string(),
        "Password reset token has already been used"
    );
    assert_eq!(
        ConfirmPasswordResetError::UserNotFound.to_string(),
        "User not found"
    );
}

#[test]
fn the_codes_are_the_php_ones() {
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_NOT_FOUND_CODE,
        "PASSWORD_RESET_TOKEN_NOT_FOUND"
    );
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_EXPIRED_CODE,
        "PASSWORD_RESET_TOKEN_EXPIRED"
    );
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_ALREADY_USED_CODE,
        "PASSWORD_RESET_TOKEN_ALREADY_USED"
    );
    assert_eq!(
        ConfirmPasswordResetError::USER_NOT_FOUND_CODE,
        "USER_NOT_FOUND"
    );
}

#[test]
fn the_templates_are_the_php_ones() {
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_NOT_FOUND_TEMPLATE,
        "error.password-reset-token-not-found"
    );
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_EXPIRED_TEMPLATE,
        "error.password-reset-token-expired"
    );
    assert_eq!(
        ConfirmPasswordResetError::TOKEN_ALREADY_USED_TEMPLATE,
        "error.password-reset-token-already-used"
    );
    assert_eq!(
        ConfirmPasswordResetError::USER_NOT_FOUND_TEMPLATE,
        "error.user-not-found"
    );
}

#[test]
fn the_failures_of_the_ports_convert_into_their_variant() {
    assert!(matches!(
        ConfirmPasswordResetError::from(UserRepositoryError::Unavailable),
        ConfirmPasswordResetError::Users(UserRepositoryError::Unavailable)
    ));
    assert!(matches!(
        ConfirmPasswordResetError::from(HashingFailed {
            reason: "failed".to_owned()
        }),
        ConfirmPasswordResetError::Hashing(_)
    ));
}

#[test]
fn a_refused_token_and_a_missing_account_keep_their_meaning() {
    assert!(matches!(
        ConfirmPasswordResetError::from(ConfirmationError::Refused(TokenRefusal::Expired)),
        ConfirmPasswordResetError::Token(TokenRefusal::Expired)
    ));
    assert!(matches!(
        ConfirmPasswordResetError::from(ConfirmationError::UserGone),
        ConfirmPasswordResetError::UserNotFound
    ));
}

#[test]
fn any_other_failure_of_the_confirmation_is_a_store_failure() {
    for failure in [
        ConfirmationError::Unavailable,
        ConfirmationError::Hook("failed".into()),
    ] {
        assert!(matches!(
            ConfirmPasswordResetError::from(failure),
            ConfirmPasswordResetError::Store(_)
        ));
    }
}
