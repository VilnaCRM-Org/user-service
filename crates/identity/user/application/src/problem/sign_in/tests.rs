use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::response::IntoResponse as _;
use user_domain::session::SessionStoreError;

use super::{
    ACCOUNT_LOCKED, INVALID_CREDENTIALS, TEMPORARILY_UNAVAILABLE, of_sign_in, retry_after_seconds,
};
use crate::command::sign_in::SignInError;

#[test]
fn wrong_credentials_are_a_401_with_a_bearer_challenge() {
    let rejection = of_sign_in(SignInError::InvalidCredentials);

    assert_eq!(rejection.problem().status, 401);
    assert_eq!(
        rejection.problem().detail.as_deref(),
        Some(INVALID_CREDENTIALS)
    );
    assert_eq!(rejection.retry_after(), None);
    let response = rejection.into_response();
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert!(response.headers().get(RETRY_AFTER).is_none());
}

#[test]
fn a_locked_account_is_a_423_that_says_how_long_to_wait() {
    let rejection = of_sign_in(SignInError::Locked {
        retry_after: Duration::from_mins(15),
    });

    assert_eq!(rejection.problem().status, 423);
    assert_eq!(rejection.problem().detail.as_deref(), Some(ACCOUNT_LOCKED));
    assert_eq!(rejection.retry_after(), Some(Duration::from_mins(15)));
    let response = rejection.into_response();
    assert_eq!(response.headers()[RETRY_AFTER], "900");
    assert!(response.headers().get(WWW_AUTHENTICATE).is_none());
}

#[test]
fn an_unavailable_lockout_store_is_a_503_that_says_how_long_to_wait() {
    let rejection = of_sign_in(SignInError::Unavailable {
        retry_after: Duration::from_millis(1500),
    });

    assert_eq!(rejection.problem().status, 503);
    assert_eq!(
        rejection.problem().detail.as_deref(),
        Some(TEMPORARILY_UNAVAILABLE)
    );
    assert_eq!(rejection.into_response().headers()[RETRY_AFTER], "2");
}

#[test]
fn another_failure_is_the_500_problem_without_headers() {
    let rejection = of_sign_in(SignInError::from(SessionStoreError));

    assert_eq!(rejection.problem().status, 500);
    assert_eq!(rejection.clone().into_problem().status, 500);
    assert!(
        rejection
            .into_response()
            .headers()
            .get(RETRY_AFTER)
            .is_none()
    );
}

#[test]
fn the_wait_is_rounded_up_and_never_zero() {
    assert_eq!(retry_after_seconds(Duration::ZERO), 1);
    assert_eq!(retry_after_seconds(Duration::from_millis(1)), 1);
    assert_eq!(retry_after_seconds(Duration::from_secs(3)), 3);
    assert_eq!(retry_after_seconds(Duration::from_millis(3001)), 4);
}
