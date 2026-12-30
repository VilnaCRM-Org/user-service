use std::time::{Duration, SystemTime};

use user_domain::confirmation::{
    MailLimitScope, MailedWriteError, ResendTooSoon, SignupMailLimitReached,
};
use user_domain::user::UserRepositoryError;

use super::ResendConfirmationError;

#[test]
fn a_store_error_becomes_the_store_variant() {
    assert_eq!(
        ResendConfirmationError::from(UserRepositoryError::Unavailable),
        ResendConfirmationError::Store(UserRepositoryError::Unavailable)
    );
}

#[test]
fn a_write_that_orders_a_mail_keeps_its_reason() {
    let reached = SignupMailLimitReached {
        scope: MailLimitScope::Everyone,
        retry_after: Duration::from_mins(1),
    };

    assert_eq!(
        ResendConfirmationError::from(MailedWriteError::Limit(reached)),
        ResendConfirmationError::MailLimit(reached)
    );
    assert_eq!(
        ResendConfirmationError::from(MailedWriteError::Store(UserRepositoryError::Unavailable)),
        ResendConfirmationError::Store(UserRepositoryError::Unavailable)
    );
}

#[test]
fn the_texts_and_codes_are_the_php_ones() {
    assert_eq!(
        ResendConfirmationError::UserNotFound.to_string(),
        "User not found"
    );
    assert_eq!(
        ResendConfirmationError::Forbidden.to_string(),
        "Access Denied."
    );
    assert_eq!(
        ResendConfirmationError::USER_NOT_FOUND_CODE,
        "USER_NOT_FOUND"
    );
    assert_eq!(
        ResendConfirmationError::USER_NOT_FOUND_TEMPLATE,
        "error.user-not-found"
    );
    let refusal = ResendConfirmationError::TooSoon(ResendTooSoon {
        retry_at: SystemTime::UNIX_EPOCH,
    });
    assert!(refusal.to_string().starts_with("Cannot send new email"));
}
