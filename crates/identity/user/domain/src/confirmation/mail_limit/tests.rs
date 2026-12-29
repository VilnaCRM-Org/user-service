use std::time::Duration;

use rstest::rstest;
use shared_domain::{Classified as _, ErrorClass};

use super::{MailLimitScope, MailedWriteError, SignupMailLimitReached};
use crate::user::UserRepositoryError;

#[rstest]
#[case(
    MailLimitScope::Everyone,
    "SIGNUP_DAILY_LIMIT_REACHED",
    "error.signup-daily-limit-reached"
)]
#[case(
    MailLimitScope::Recipient,
    "SIGNUP_RECIPIENT_LIMIT_REACHED",
    "error.signup-recipient-limit-reached"
)]
#[case(
    MailLimitScope::Client,
    "SIGNUP_CLIENT_LIMIT_REACHED",
    "error.signup-client-limit-reached"
)]
#[case(
    MailLimitScope::Account,
    "EMAIL_CHANGE_LIMIT_REACHED",
    "error.email-change-limit-reached"
)]
fn a_used_up_limit_has_a_stable_code_and_may_be_tried_again_later(
    #[case] scope: MailLimitScope,
    #[case] code: &str,
    #[case] template: &str,
) {
    let reached = SignupMailLimitReached {
        scope,
        retry_after: Duration::from_mins(5),
    };

    assert_eq!(reached.code(), code);
    assert_eq!(reached.translation_template(), template);
    assert_eq!(
        MailedWriteError::from(reached).to_string(),
        "a daily limit of the confirmation mails is used up"
    );
    assert_eq!(
        MailedWriteError::from(reached).class(),
        ErrorClass::Transient
    );
}

#[test]
fn a_refusal_of_the_store_keeps_its_class() {
    let duplicate = UserRepositoryError::DuplicateEmail {
        email: "a@b.c".to_owned(),
    };

    assert_eq!(
        MailedWriteError::from(duplicate).class(),
        ErrorClass::Conflict
    );
}
