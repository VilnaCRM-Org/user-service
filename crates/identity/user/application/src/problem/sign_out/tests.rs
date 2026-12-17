use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use user_domain::session::{SessionStoreError, SignOutError};

use super::of_sign_out;
use crate::command::sign_out::SignOutFailure;

#[test]
fn an_unauthenticated_caller_gets_the_401_with_the_bearer_challenge() {
    let rejection = of_sign_out(SignOutFailure::Unauthenticated);

    assert_eq!(rejection.problem().status, 401);
    assert_eq!(
        rejection.problem().detail.as_deref(),
        Some("Authentication required.")
    );
    let response = rejection.into_response();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[test]
fn a_failure_is_the_500_problem_without_detail() {
    let rejection = of_sign_out(SignOutFailure::Failed(SignOutError::Store(
        SessionStoreError,
    )));

    assert_eq!(rejection.problem().status, 500);
    assert_eq!(rejection.problem().detail, None);
}
