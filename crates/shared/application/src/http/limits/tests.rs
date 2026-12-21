use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::post;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::Value;
use tower::ServiceExt as _;

use super::{BodyLimits, limit_body};
use crate::http::extract::ApiJson;

const LIMITS: BodyLimits = BodyLimits {
    max_body: 64,
    avatar_max: 2048,
};

#[rstest]
#[case("/api/users", 64)]
#[case("/api/users/abc", 64)]
#[case("/api/users/abc/avatar", 2048 + 1_048_576)]
#[case("/api/users//avatar", 64)]
#[case("/api/users/a/b/avatar", 64)]
#[case("/api/users/abc/avatars", 64)]
#[case("/other/abc/avatar", 64)]
fn the_avatar_upload_gets_its_own_limit(#[case] path: &str, #[case] expected: usize) {
    assert_eq!(LIMITS.limit_for(path), expected);
}

#[test]
fn the_general_limit_wins_when_it_is_larger_than_the_avatar_limit() {
    let limits = BodyLimits {
        max_body: 10_000_000,
        avatar_max: 1,
    };

    assert_eq!(limits.limit_for("/api/users/a/avatar"), 10_000_000);
}

#[test]
fn the_avatar_limit_does_not_overflow() {
    let limits = BodyLimits {
        max_body: 1,
        avatar_max: usize::MAX,
    };

    assert_eq!(limits.limit_for("/api/users/a/avatar"), usize::MAX);
}

async fn echo(ApiJson(body): ApiJson<Value>) -> String {
    body.to_string()
}

fn router() -> Router {
    Router::new()
        .route("/api/users", post(echo))
        .route("/api/users/{id}/avatar", post(echo))
        .layer(from_fn_with_state(LIMITS, limit_body))
}

async fn send(uri: &str, body: String, declare: bool) -> (StatusCode, Value) {
    let mut request = Request::post(uri).header("content-type", "application/json");
    if !declare {
        request = request.header("transfer-encoding", "chunked");
    }
    let response = router()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn json_of(length: usize) -> String {
    format!(r#"{{"a":"{}"}}"#, "x".repeat(length))
}

#[tokio::test]
async fn a_body_within_the_limit_reaches_the_handler() {
    let (status, _body) = send("/api/users", json_of(10), true).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_declared_length_above_the_limit_is_a_413_problem() {
    let request = Request::post("/api/users")
        .header("content-type", "application/json")
        .header("content-length", "65")
        .body(Body::empty())
        .unwrap();

    let response = router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["detail"], "Request body too large.");
}

#[tokio::test]
async fn a_body_read_beyond_the_limit_is_a_413_problem() {
    let request = Request::post("/api/users")
        .header("content-type", "application/json")
        .body(Body::from(json_of(100)))
        .unwrap();

    let response = router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["detail"], "Request body too large.");
}

#[tokio::test]
async fn an_avatar_upload_may_exceed_the_general_limit() {
    let (status, _body) = send("/api/users/abc/avatar", json_of(1000), true).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_chunked_body_is_limited_as_it_is_read() {
    let (status, body) = send("/api/users", json_of(100), false).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["type"], "/errors/413");
}

#[tokio::test]
async fn a_declared_length_equal_to_the_limit_reaches_the_handler() {
    let body = json_of(56);
    assert_eq!(body.len(), 64);
    let request = Request::post("/api/users")
        .header("content-type", "application/json")
        .header("content-length", "64")
        .body(Body::from(body))
        .unwrap();

    let response = router().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}
