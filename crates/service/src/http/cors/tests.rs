use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use rstest::rstest;
use test_support::log::LogRecorder;
use tower::ServiceExt as _;

use super::{Cors, cross_origin};

const ALLOWED: &str = r"^https?://(localhost|app\.example\.com)(:[0-9]+)?$";

async fn ok() -> &'static str {
    "ok"
}

async fn call(pattern: &str, request: Request<Body>) -> (StatusCode, HeaderMap) {
    let response = Router::new()
        .route("/api/users", get(ok))
        .layer(from_fn_with_state(
            Arc::new(Cors::new(pattern)),
            cross_origin,
        ))
        .oneshot(request)
        .await
        .unwrap();
    (response.status(), response.headers().clone())
}

fn with_origin(origin: &str) -> Request<Body> {
    Request::get("/api/users")
        .header("origin", origin)
        .body(Body::empty())
        .unwrap()
}

fn preflight(origin: &str) -> Request<Body> {
    Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/users")
        .header("origin", origin)
        .header("access-control-request-method", "POST")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn an_allowed_origin_gets_the_headers_with_credentials() {
    let (status, headers) = call(ALLOWED, with_origin("https://app.example.com")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["access-control-allow-origin"],
        "https://app.example.com"
    );
    assert_eq!(headers["access-control-allow-credentials"], "true");
    assert_eq!(headers["access-control-expose-headers"], "Link");
    assert_eq!(headers["vary"], "Origin");
}

#[rstest]
#[case("https://evil.example.org")]
#[case("https://app.example.com.evil.org")]
#[tokio::test]
async fn an_unlisted_origin_gets_no_cors_header(#[case] origin: &str) {
    let (status, headers) = call(ALLOWED, with_origin(origin)).await;

    assert_eq!(status, StatusCode::OK);
    assert!(!headers.contains_key("access-control-allow-origin"));
    assert!(!headers.contains_key("access-control-allow-credentials"));
}

#[tokio::test]
async fn a_request_without_an_origin_gets_no_cors_header() {
    let (_status, headers) = call(
        ALLOWED,
        Request::get("/api/users").body(Body::empty()).unwrap(),
    )
    .await;

    assert!(!headers.contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn the_preflight_of_an_allowed_origin_is_answered_with_the_php_headers() {
    let (status, headers) = call(ALLOWED, preflight("http://localhost:3000")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["access-control-allow-origin"],
        "http://localhost:3000"
    );
    assert_eq!(headers["access-control-allow-credentials"], "true");
    assert_eq!(
        headers["access-control-allow-methods"],
        "GET, POST, PUT, PATCH, DELETE"
    );
    assert_eq!(
        headers["access-control-allow-headers"],
        "Content-Type, Authorization, X-Request-Id, X-Correlation-Id"
    );
    assert_eq!(headers["access-control-max-age"], "3600");
}

#[tokio::test]
async fn the_preflight_of_an_unlisted_origin_gets_no_cors_header() {
    let (status, headers) = call(ALLOWED, preflight("https://evil.example.org")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(!headers.contains_key("access-control-allow-origin"));
    assert!(!headers.contains_key("access-control-allow-methods"));
}

#[tokio::test]
async fn an_options_request_without_a_requested_method_is_not_a_preflight() {
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/users")
        .header("origin", "http://localhost")
        .body(Body::empty())
        .unwrap();

    let (status, headers) = call(ALLOWED, request).await;

    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(headers["access-control-allow-origin"], "http://localhost");
}

#[tokio::test]
async fn the_default_pattern_allows_no_origin() {
    let (_status, headers) = call("(?!)", with_origin("http://localhost")).await;

    assert!(!headers.contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn a_pattern_that_does_not_compile_allows_no_origin_and_is_logged() {
    let (recorder, _guard) = LogRecorder::install();

    let (_status, headers) = call("(", with_origin("http://localhost")).await;

    assert!(!headers.contains_key("access-control-allow-origin"));
    assert_eq!(recorder.lines().len(), 1);
}

#[tokio::test]
async fn the_origin_is_matched_without_regard_to_case() {
    let (_status, headers) = call(ALLOWED, with_origin("HTTPS://APP.EXAMPLE.COM")).await;

    assert_eq!(
        headers["access-control-allow-origin"],
        "HTTPS://APP.EXAMPLE.COM"
    );
}

fn preflight_requesting(headers: &str) -> Request<Body> {
    Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/users")
        .header("origin", "http://localhost")
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", headers)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn a_preflight_may_ask_for_every_allowed_header_in_any_case() {
    let request =
        preflight_requesting("authorization, Content-Type ,x-correlation-id,X-REQUEST-ID");

    let (status, headers) = call(ALLOWED, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["access-control-allow-origin"], "http://localhost");
}

#[rstest::rstest]
#[case("x-not-allowed")]
#[case("authorization, x-not-allowed")]
#[tokio::test]
async fn a_preflight_that_asks_for_an_unlisted_header_is_refused(#[case] requested: &str) {
    let response = Router::new()
        .route("/api/users", get(ok))
        .layer(from_fn_with_state(
            Arc::new(Cors::new(ALLOWED)),
            cross_origin,
        ))
        .oneshot(preflight_requesting(requested))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(
        !response
            .headers()
            .contains_key("access-control-allow-origin")
    );
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(&body[..], b"Unauthorized header x-not-allowed");
}

#[tokio::test]
async fn a_requested_header_list_that_is_no_text_asks_for_nothing_unlisted() {
    let mut request = preflight_requesting("authorization");
    request.headers_mut().insert(
        "access-control-request-headers",
        axum::http::HeaderValue::from_bytes(b"\xff").unwrap(),
    );

    let (status, headers) = call(ALLOWED, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["access-control-allow-origin"], "http://localhost");
}

#[rstest]
#[case("https://app\\.example\\.com", "https://app.example.com.evil.org")]
#[case(
    "https://app\\.example\\.com",
    "https://evil.org/https://app.example.com"
)]
#[case(
    "https://a\\.example\\.com|https://b\\.example\\.com",
    "https://b.example.com.evil.org"
)]
#[tokio::test]
async fn a_pattern_without_anchors_cannot_match_a_longer_origin(
    #[case] pattern: &str,
    #[case] origin: &str,
) {
    let (_status, headers) = call(pattern, with_origin(origin)).await;

    assert!(!headers.contains_key("access-control-allow-origin"));
}

#[rstest]
#[case("https://app\\.example\\.com", "https://app.example.com")]
#[case(
    "https://a\\.example\\.com|https://b\\.example\\.com",
    "https://b.example.com"
)]
#[case("^https://app\\.example\\.com$", "https://app.example.com")]
#[tokio::test]
async fn an_unanchored_pattern_still_matches_the_whole_origin(
    #[case] pattern: &str,
    #[case] origin: &str,
) {
    let (_status, headers) = call(pattern, with_origin(origin)).await;

    assert_eq!(headers["access-control-allow-origin"], origin);
}
