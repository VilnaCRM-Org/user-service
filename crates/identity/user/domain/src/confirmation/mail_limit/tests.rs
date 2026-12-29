use std::time::Duration;

use shared_domain::{Classified as _, ErrorClass};

use super::{MailedWriteError, SignupMailLimitReached};
use crate::user::UserRepositoryError;

#[test]
fn a_used_up_day_has_a_stable_code_and_may_be_tried_again_later() {
    let reached = SignupMailLimitReached {
        retry_after: Duration::from_mins(5),
    };

    assert_eq!(SignupMailLimitReached::CODE, "SIGNUP_DAILY_LIMIT_REACHED");
    assert_eq!(
        SignupMailLimitReached::TRANSLATION_TEMPLATE,
        "error.signup-daily-limit-reached"
    );
    assert_eq!(
        MailedWriteError::from(reached).to_string(),
        "the sign-up mails of the day are used up"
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
