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
use user_domain::password_reset::PasswordResetStoreError;

use super::router;
use crate::command::request_password_reset::{RequestPasswordReset, RequestPasswordResetError};
use crate::testing::{LANGUAGES, language_bus, send_in};

type Outcome = fn() -> Result<(), RequestPasswordResetError>;

fn app(bus: Arc<FakeCommandBus>) -> Router {
    let state: Arc<dyn CommandBus> = bus;
    router::<Arc<dyn CommandBus>>()
        .split_for_parts()
        .0
        .with_state(state)
}

fn answering(outcome: Outcome) -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(
        move |_command: RequestPasswordReset| outcome(),
    ))
}

fn post(content_type: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/reset-password")
        .header(CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn json_post(body: &Value) -> Request<Body> {
    post("application/json", &body.to_string())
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
async fn a_valid_address_gets_204_without_a_body_and_dispatches_the_normalised_command() {
    let bus = Arc::new(FakeCommandBus::handling(|command: RequestPasswordReset| {
        assert_eq!(command.email, "reset@example.com");
        Ok(())
    }));

    let response = app(Arc::clone(&bus))
        .oneshot(json_post(&json!({"email": "Reset@Example.com"})))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(body_of(response).await.len(), 0);
    assert_eq!(bus.dispatched(), ["RequestPasswordReset"]);
}

#[tokio::test]
async fn the_ld_json_content_type_is_accepted() {
    let response = app(answering(|| Ok(())))
        .oneshot(post("application/ld+json", r#"{"email":"a@b.co"}"#))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_missing_blank_or_invalid_address_is_422_and_dispatches_nothing() {
    for body in [json!({}), json!({"email": ""}), json!({"email": "nope"})] {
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
async fn an_address_over_254_characters_is_422() {
    let email = format!("{}@b.co", "a".repeat(250));

    let response = app(answering(|| Ok(())))
        .oneshot(json_post(&json!({ "email": email })))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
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
async fn an_address_over_its_limit_is_a_429_problem_with_the_translation_key() {
    let response = app(answering(|| Err(RequestPasswordResetError::RateLimited)))
        .oneshot(json_post(&json!({"email": "a@b.co"})))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let body: Value = serde_json::from_slice(&body_of(response).await).unwrap();
    assert_eq!(body["detail"], "error.password-reset-rate-limit-exceeded");
}

#[tokio::test]
async fn a_store_that_fails_is_a_500_problem() {
    let response = app(answering(|| {
        Err(RequestPasswordResetError::Store(PasswordResetStoreError))
    }))
    .oneshot(json_post(&json!({"email": "a@b.co"})))
    .await
    .unwrap();

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn the_mail_is_asked_for_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let (bus, languages) = language_bus(|command: &RequestPasswordReset| command.locale);

        let status = send_in(app(bus), json_post(&json!({"email": "a@b.co"})), tag).await;

        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(languages.taken(), [locale], "{tag}");
    }
}
