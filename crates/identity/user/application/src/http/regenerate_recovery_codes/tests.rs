use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;

use crate::command::two_factor::doubles::Parts;
use crate::http::two_factor::harness::{app, post, post_as_user};

const URI: &str = "/2fa/recovery-codes";

#[tokio::test]
async fn a_recent_session_answers_200_with_eight_new_codes() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, "").await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body["recovery_codes"].as_array().unwrap().len(), 8);
}

#[tokio::test]
async fn an_account_without_two_factor_authentication_is_a_403() {
    let app = app(Parts::started());

    let answer = post_as_user(&app, URI, "").await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn no_token_is_a_401_with_the_bearer_challenge() {
    let app = app(Parts::enabled());

    let answer = post(&app, URI, "", None).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer");
}
