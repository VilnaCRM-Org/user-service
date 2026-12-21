use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::post;
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::reject_batch;
use crate::http::limits::BodyLimits;

const LIMITS: BodyLimits = BodyLimits {
    max_body: 64,
    avatar_max: 0,
};

async fn explorer() -> &'static str {
    "explorer"
}

async fn echo(body: String) -> String {
    body
}

async fn send(method: Method, path: &str, body: &str) -> (StatusCode, String) {
    let router = Router::new()
        .route("/api/graphql", post(echo).get(explorer))
        .route("/api/other", post(echo))
        .layer(from_fn_with_state(LIMITS, reject_batch));
    let request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[rstest]
#[case("[]")]
#[case(r#"[{"query":"{ a }"}]"#)]
#[case("  \n\t[{\"query\":\"{ a }\"}]")]
#[tokio::test]
async fn a_list_is_the_400_about_blank_problem(#[case] body: &str) {
    let (status, text) = send(Method::POST, "/api/graphql", body).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({
            "type": "about:blank",
            "title": "Bad Request",
            "status": 400,
            "detail": "GraphQL batch requests are not allowed. Use individual requests (OWASP API2:2023).",
        })
    );
}

#[rstest]
#[case(Method::POST, "/api/graphql", r#"{"query":"{ a }"}"#)]
#[case(Method::POST, "/api/graphql", "")]
#[case(Method::POST, "/api/other", "[1]")]
#[case(Method::GET, "/api/graphql", "[1]")]
#[tokio::test]
async fn every_other_request_passes_with_its_body(
    #[case] method: Method,
    #[case] path: &str,
    #[case] body: &str,
) {
    let (status, text) = send(method.clone(), path, body).await;

    assert_eq!(status, StatusCode::OK);
    if method == Method::POST {
        assert_eq!(text, body);
    }
}

#[tokio::test]
async fn a_body_above_the_limit_is_the_413_problem() {
    let (status, text) = send(Method::POST, "/api/graphql", &"x".repeat(100)).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(text.contains("Request body too large."));
}
