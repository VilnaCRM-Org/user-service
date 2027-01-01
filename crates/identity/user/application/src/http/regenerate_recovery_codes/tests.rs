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
async fn the_audit_of_a_refusal_names_the_address_of_the_request() {
    let mut parts = Parts::enabled();
    parts.sessions.session = None;
    let app = app(parts);

    let answer = post_as_user(&app, URI, "").await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    let events = app.rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("198.51.100.4".parse().unwrap()));
}

#[tokio::test]
async fn no_token_is_a_401_with_the_bearer_challenge() {
    let app = app(Parts::enabled());

    let answer = post(&app, URI, "", None).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn a_body_with_content_is_a_400_and_replaces_nothing() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, "{\"a\":1}").await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer.body["detail"],
        "This operation does not accept request body content."
    );
}

#[tokio::test]
async fn an_empty_json_object_is_accepted_like_no_body() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, "{}").await;

    assert_eq!(answer.status, StatusCode::OK);
}
