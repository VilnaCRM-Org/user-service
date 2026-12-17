use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn;
use axum::routing::get;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::Value;
use tower::ServiceExt as _;

use super::{is_uuid, reject_invalid_user_id};

#[rstest]
#[case("018f3c1e-7b7a-7c3e-8f6e-0123456789ab", true)]
#[case("018F3C1E-7B7A-7C3E-8F6E-0123456789AB", true)]
#[case("018f3c1e-7b7a-7c3e-8f6e-0123456789a", false)]
#[case("018f3c1e7b7a7c3e8f6e0123456789ab", false)]
#[case("018f3c1e-7b7a-7c3e-8f6e-0123456789ag", false)]
#[case("018f3c1e-7b7a-7c3e-8f6e-0123456789ab-1", false)]
#[case("", false)]
fn recognises_a_uuid(#[case] value: &str, #[case] expected: bool) {
    assert_eq!(is_uuid(value), expected);
}

async fn show() -> &'static str {
    "shown"
}

fn router() -> Router {
    Router::new()
        .route("/api/users/{id}", get(show))
        .route("/api/users/{id}/avatar", get(show))
        .route("/api/other/{id}", get(show))
        .route("/api/users/{name}/by-name", get(show))
        .route_layer(from_fn(reject_invalid_user_id))
}

async fn status_of(uri: &str) -> (StatusCode, Value) {
    let response = router()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[rstest]
#[case("/api/users/018f3c1e-7b7a-7c3e-8f6e-0123456789ab")]
#[case("/api/users/018f3c1e-7b7a-7c3e-8f6e-0123456789ab/avatar")]
#[case("/api/other/not-a-uuid")]
#[case("/api/users/anything/by-name")]
#[tokio::test]
async fn a_valid_id_or_another_route_reaches_the_handler(#[case] uri: &str) {
    assert_eq!(status_of(uri).await.0, StatusCode::OK);
}

#[rstest]
#[case("/api/users/not-a-uuid")]
#[case("/api/users/not-a-uuid/avatar")]
#[tokio::test]
async fn an_id_that_is_no_uuid_is_the_404_problem(#[case] uri: &str) {
    let (status, body) = status_of(uri).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["type"], "/errors/404");
    assert_eq!(body["title"], "error.not.found.http");
}
