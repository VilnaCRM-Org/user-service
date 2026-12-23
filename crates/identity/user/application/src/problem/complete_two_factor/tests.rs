use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use user_domain::session::SessionStoreError;

use super::of_complete;
use crate::command::complete_two_factor::CompleteTwoFactorError;

#[test]
fn an_unknown_or_ended_step_is_a_401_with_the_bearer_challenge_and_its_code() {
    let rejection = of_complete(&CompleteTwoFactorError::SessionExpired);

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 401);
    assert_eq!(
        problem.detail.as_deref(),
        Some("Invalid or expired two-factor session.")
    );
    assert_eq!(problem.code(), Some("TWO_FACTOR_SESSION_EXPIRED"));
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[test]
fn a_wrong_code_is_a_401_with_the_bearer_challenge_and_its_code() {
    let rejection = of_complete(&CompleteTwoFactorError::CodeInvalid);

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 401);
    assert_eq!(problem.detail.as_deref(), Some("Invalid two-factor code."));
    assert_eq!(problem.code(), Some("TWO_FACTOR_CODE_INVALID"));
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[test]
fn a_failed_dependency_is_a_500_without_a_challenge() {
    let error = CompleteTwoFactorError::from(SessionStoreError);

    let rejection = of_complete(&error);

    let response = rejection.clone().into_response();
    assert_eq!(rejection.into_problem().status, 500);
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}

#[test]
fn a_locked_second_factor_is_a_423_with_retry_after_and_no_challenge() {
    let rejection = of_complete(&CompleteTwoFactorError::Locked {
        retry_after: std::time::Duration::from_mins(15),
    });

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 423);
    assert_eq!(
        problem.detail.as_deref(),
        Some("Too many two-factor attempts. Try again later.")
    );
    assert_eq!(problem.code(), Some("TWO_FACTOR_TOO_MANY_ATTEMPTS"));
    assert_eq!(response.headers()["retry-after"], "900");
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}

#[test]
fn the_other_refusals_carry_no_retry_after() {
    let response = of_complete(&CompleteTwoFactorError::CodeInvalid).into_response();

    assert!(!response.headers().contains_key("retry-after"));
}

#[test]
fn a_busy_hasher_is_a_503_with_retry_after_and_no_challenge() {
    let rejection = of_complete(&CompleteTwoFactorError::Unavailable {
        retry_after: std::time::Duration::from_secs(1),
    });

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 503);
    assert_eq!(
        problem.detail.as_deref(),
        Some("The service is temporarily unavailable. Please try again later.")
    );
    assert_eq!(response.headers()["retry-after"], "1");
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}

#[test]
fn a_sign_in_overtaken_by_a_change_is_the_401_of_a_wrong_password() {
    let problem = of_complete(&CompleteTwoFactorError::CredentialsChanged).into_problem();

    assert_eq!(problem.status, 401);
    assert_eq!(problem.detail.as_deref(), Some("Invalid credentials."));
    assert_eq!(problem.code(), None);
}
