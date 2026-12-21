use rstest::rstest;
use shared_application::outbox::EnvelopeError;
use shared_domain::BusError;
use user_domain::credential::HashingFailed;
use user_domain::password_reset::{ConfirmationError, TokenRefusal};
use user_domain::user::UserRepositoryError;

use super::of_confirm_password_reset;
use crate::command::confirm_password_reset::ConfirmPasswordResetError;

#[rstest]
#[case::unknown(
    ConfirmPasswordResetError::Token(TokenRefusal::NotFound),
    404,
    "PASSWORD_RESET_TOKEN_NOT_FOUND",
    "error.password-reset-token-not-found"
)]
#[case::expired(
    ConfirmPasswordResetError::Token(TokenRefusal::Expired),
    400,
    "PASSWORD_RESET_TOKEN_EXPIRED",
    "error.password-reset-token-expired"
)]
#[case::used(
    ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed),
    400,
    "PASSWORD_RESET_TOKEN_ALREADY_USED",
    "error.password-reset-token-already-used"
)]
#[case::missing_account(
    ConfirmPasswordResetError::UserNotFound,
    404,
    "USER_NOT_FOUND",
    "error.user-not-found"
)]
fn a_refusal_is_a_translated_problem_with_its_status_and_code(
    #[case] error: ConfirmPasswordResetError,
    #[case] status: u16,
    #[case] code: &str,
    #[case] template: &str,
) {
    let problem = of_confirm_password_reset(BusError::Handler(error));

    assert_eq!(problem.status, status);
    assert_eq!(problem.code(), Some(code));
    assert_eq!(problem.translation().unwrap().key, template);
}

#[test]
fn every_other_failure_is_the_internal_problem() {
    let failures = [
        ConfirmPasswordResetError::Users(UserRepositoryError::Unavailable),
        ConfirmPasswordResetError::Hashing(HashingFailed {
            reason: "failed".to_owned(),
        }),
        ConfirmPasswordResetError::Event(EnvelopeError::Time),
        ConfirmPasswordResetError::Store(ConfirmationError::Unavailable),
    ];

    for failure in failures {
        let problem = of_confirm_password_reset(BusError::Handler(failure));

        assert_eq!(problem.status, 500);
        assert_eq!(problem.code(), None);
        assert!(problem.translation().is_none());
    }
}

#[test]
fn a_command_without_a_handler_is_the_internal_problem() {
    let problem = of_confirm_password_reset(BusError::NotRegistered {
        message: "ConfirmPasswordReset",
    });

    assert_eq!(problem.status, 500);
}
