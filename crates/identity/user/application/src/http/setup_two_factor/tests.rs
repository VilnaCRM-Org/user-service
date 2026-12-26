use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use serde_json::json;

use super::SetupTwoFactorOutput;
use crate::command::two_factor::doubles::{EMAIL, Parts, SECRET, user_record};
use crate::http::two_factor::TwoFactorState;
use crate::http::two_factor::harness::{app, post, post_as_user};
use crate::http::two_factor_router;

const URI: &str = "/2fa/setup";

#[tokio::test]
async fn a_setup_answers_the_secret_and_the_uri() {
    let app = app(Parts::of(user_record(false, None)));

    for body in ["", "{}", " {} "] {
        let answer = post_as_user(&app, URI, body).await;

        assert_eq!(answer.status, StatusCode::OK, "{body:?}");
        assert_eq!(
            answer.body,
            json!({
                "otpauth_uri": format!("otpauth://totp/{EMAIL}?secret={SECRET}"),
                "secret": SECRET,
            })
        );
    }
}

#[tokio::test]
async fn a_body_with_content_is_a_400_and_starts_nothing() {
    let app = app(Parts::of(user_record(false, None)));

    let answer = post_as_user(&app, URI, "{\"a\":1}").await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer.body["detail"],
        "This operation does not accept request body content."
    );
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_is_a_409() {
    let app = app(Parts::enabled());

    let answer = post_as_user(&app, URI, "").await;

    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(
        answer.body["detail"],
        "Two-factor authentication is already enabled."
    );
}

#[tokio::test]
async fn the_audit_of_a_refusal_names_the_address_of_the_request() {
    let mut parts = Parts::of(user_record(false, None));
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
    let app = app(Parts::started());

    let answer = post(&app, URI, "", None).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer");
}

#[test]
fn the_debug_form_hides_the_secret() {
    let output = SetupTwoFactorOutput {
        otpauth_uri: "otpauth://x".to_owned(),
        secret: SECRET.to_owned(),
    };

    assert!(!format!("{output:?}").contains(SECRET));
}

#[test]
fn the_service_token_answer_is_documented_as_a_403_problem() {
    let (_router, document) = two_factor_router::<TwoFactorState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let responses = &document["paths"]["/2fa/setup"]["post"]["responses"];

    assert!(
        responses["403"]["content"]
            .as_object()
            .unwrap()
            .contains_key("application/problem+json")
    );
}
