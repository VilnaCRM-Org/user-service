use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use shared_domain::CommandBus;
use test_support::bus::FakeCommandBus;
use tower::ServiceExt as _;
use user_domain::password_reset::{ConfirmationError, TokenRefusal};

use super::router;
use crate::command::confirm_password_reset::{ConfirmPasswordReset, ConfirmPasswordResetError};
use crate::testing::{LANGUAGES, language_bus, send_in};

type Outcome = fn() -> Result<(), ConfirmPasswordResetError>;

fn app(bus: Arc<FakeCommandBus>) -> Router {
    let state: Arc<dyn CommandBus> = bus;
    router::<Arc<dyn CommandBus>>()
        .split_for_parts()
        .0
        .with_state(state)
}

fn answering(outcome: Outcome) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(
        move |_command: ConfirmPasswordReset| outcome(),
    ))
}

fn post(content_type: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/reset-password/confirm")
        .header(CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn json_post(body: &Value) -> Request<Body> {
    post("application/json", &body.to_string())
}

fn valid() -> Value {
    json!({"token": "reset-token", "newPassword": "passWORD1"})
}

async fn body_of(response: axum::response::Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

#[tokio::test]
async fn a_valid_confirmation_gets_204_without_a_body_and_dispatches_the_command() {
    let bus = Arc::new(FakeCommandBus::handling(|command: ConfirmPasswordReset| {
        assert_eq!(command.token, "reset-token");
        assert_eq!(command.new_password, "passWORD1");
        Ok(())
    }));

    let response = app(Arc::clone(&bus))
        .oneshot(json_post(&valid()))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(body_of(response).await.len(), 0);
    assert_eq!(bus.dispatched(), ["ConfirmPasswordReset"]);
}

#[tokio::test]
async fn the_ld_json_content_type_is_accepted() {
    let response = app(answering(|| Ok(())))
        .oneshot(post(
            "application/ld+json",
            r#"{"token":"t","newPassword":"passWORD1"}"#,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_missing_blank_or_non_compliant_field_is_422_and_dispatches_nothing() {
    let bodies = [
        json!({}),
        json!({"token": "", "newPassword": "passWORD1"}),
        json!({"token": "t"}),
        json!({"newPassword": "passWORD1"}),
        json!({"token": "t", "newPassword": "short"}),
        json!({"token": "t", "newPassword": "nouppercase1"}),
        json!({"token": "t", "newPassword": "NoDigitsHere"}),
        json!({"token": "x".repeat(256), "newPassword": "passWORD1"}),
    ];
    for body in bodies {
        let bus = answering(|| Ok(()));

        let response = app(Arc::clone(&bus))
            .oneshot(json_post(&body))
            .await
            .unwrap();

        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}"
        );
        assert_eq!(bus.dispatched().len(), 0);
    }
}

#[tokio::test]
async fn the_violations_name_the_fields_of_the_body() {
    let response = app(answering(|| Ok(())))
        .oneshot(json_post(&json!({})))
        .await
        .unwrap();

    let body: Value = serde_json::from_slice(&body_of(response).await).unwrap();
    let paths: Vec<&str> = body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["propertyPath"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["newPassword", "token"]);
}

#[tokio::test]
async fn a_body_that_is_not_json_is_400() {
    let response = app(answering(|| Ok(())))
        .oneshot(post("application/json", "{"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_unknown_token_is_a_404_problem_with_the_php_code() {
    let response = app(answering(|| {
        Err(ConfirmPasswordResetError::Token(TokenRefusal::NotFound))
    }))
    .oneshot(json_post(&valid()))
    .await
    .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: Value = serde_json::from_slice(&body_of(response).await).unwrap();
    assert_eq!(body["detail"], "error.password-reset-token-not-found");
}

#[tokio::test]
async fn an_expired_or_used_token_is_a_400_problem() {
    let outcomes: [(Outcome, &str); 2] = [
        (
            || Err(ConfirmPasswordResetError::Token(TokenRefusal::Expired)),
            "error.password-reset-token-expired",
        ),
        (
            || Err(ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed)),
            "error.password-reset-token-already-used",
        ),
    ];
    for (outcome, detail) in outcomes {
        let response = app(answering(outcome))
            .oneshot(json_post(&valid()))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_slice(&body_of(response).await).unwrap();
        assert_eq!(body["detail"], detail);
    }
}

#[tokio::test]
async fn a_store_that_fails_is_a_500_problem() {
    let response = app(answering(|| {
        Err(ConfirmPasswordResetError::Store(
            ConfirmationError::Unavailable,
        ))
    }))
    .oneshot(json_post(&valid()))
    .await
    .unwrap();

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn the_notice_is_asked_for_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let (bus, languages) = language_bus(|command: &ConfirmPasswordReset| command.locale);

        let status = send_in(app(bus), json_post(&valid()), tag).await;

        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(languages.taken(), [locale], "{tag}");
    }
}
