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
