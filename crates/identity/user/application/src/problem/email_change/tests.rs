use shared_domain::BusError;
use user_domain::email_change::EmailChangeError;

use super::{SUPERSEDED_DETAIL, of_email_change};
use crate::command::email_change::EmailChangeTokenError;

fn problem(error: EmailChangeTokenError) -> shared_application::http::Problem {
    of_email_change(BusError::Handler(error))
}

#[test]
fn an_unknown_token_is_the_404_problem_with_its_code_and_template() {
    let problem = problem(EmailChangeTokenError::TokenNotFound);

    assert_eq!(problem.status, 404);
    assert_eq!(problem.code(), Some("EMAIL_CHANGE_TOKEN_NOT_FOUND"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.email-change-token-not-found")
    );
}

#[test]
fn an_expired_token_is_the_400_problem_with_its_code_and_template() {
    let problem = problem(EmailChangeTokenError::TokenExpired);

    assert_eq!(problem.status, 400);
    assert_eq!(problem.code(), Some("EMAIL_CHANGE_TOKEN_EXPIRED"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.email-change-token-expired")
    );
}

#[test]
fn an_address_that_another_account_owns_is_the_409_problem_of_the_registration() {
    let problem = problem(EmailChangeTokenError::DuplicateEmail);

    assert_eq!(problem.status, 409);
    assert_eq!(problem.code(), Some("EMAIL_ALREADY_REGISTERED"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("email.not.unique")
    );
}

#[test]
fn a_superseded_request_is_the_409_problem() {
    let problem = problem(EmailChangeTokenError::Superseded);

    assert_eq!(problem.status, 409);
    assert_eq!(problem.code(), Some("EMAIL_CHANGE_SUPERSEDED"));
    assert_eq!(problem.detail.as_deref(), Some(SUPERSEDED_DETAIL));
}

#[test]
fn a_failed_store_and_a_missing_handler_are_the_500_problem() {
    assert_eq!(
        problem(EmailChangeTokenError::Store(EmailChangeError::Unavailable)).status,
        500
    );
    assert_eq!(
        of_email_change(BusError::NotRegistered {
            message: "ConfirmEmailChange"
        })
        .status,
        500
    );
}
