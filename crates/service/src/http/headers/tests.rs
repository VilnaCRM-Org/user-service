use axum::Router;
use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, ETAG, LAST_MODIFIED, SERVER};
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn;
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use rstest::rstest;
use tower::ServiceExt as _;

use super::{DEFAULT_CONTENT_SECURITY_POLICY, secure_response};

async fn cached() -> Response {
    (
        [
            (CACHE_CONTROL, "public, max-age=60"),
            (ETAG, "\"v1\""),
            (LAST_MODIFIED, "Mon, 01 Jan 2024 00:00:00 GMT"),
            (SERVER, "nginx"),
        ],
        "bytes",
    )
        .into_response()
}

async fn missing() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(CACHE_CONTROL, "public"), (ETAG, "\"v1\"")],
    )
        .into_response()
}

async fn page() -> Response {
    ([(CONTENT_SECURITY_POLICY, "default-src 'self'")], "page").into_response()
}

async fn get_headers(uri: &str) -> axum::http::HeaderMap {
    Router::new()
        .route("/api/avatars/{key}", get(cached))
        .route("/api/avatars/gone/{key}", get(missing))
        .route("/api/users", get(cached))
        .route("/page", get(page))
        .layer(from_fn(secure_response))
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
        .headers()
        .clone()
}

#[rstest]
#[case("strict-transport-security", "max-age=31536000; includeSubDomains")]
#[case("x-content-type-options", "nosniff")]
#[case("x-frame-options", "DENY")]
#[case("referrer-policy", "strict-origin-when-cross-origin")]
#[case(
    "permissions-policy",
    "camera=(), microphone=(), geolocation=(), payment=(), usb=()"
)]
#[case("content-security-policy", DEFAULT_CONTENT_SECURITY_POLICY)]
#[tokio::test]
async fn every_response_carries_the_php_security_headers(#[case] name: &str, #[case] value: &str) {
    assert_eq!(get_headers("/api/users").await[name], value);
}

#[tokio::test]
async fn a_response_is_uncacheable_and_loses_server_etag_and_last_modified() {
    let headers = get_headers("/api/users").await;

    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert!(!headers.contains_key(ETAG));
    assert!(!headers.contains_key(LAST_MODIFIED));
    assert!(!headers.contains_key(SERVER));
}

#[tokio::test]
async fn a_successful_avatar_serve_keeps_its_cache_headers() {
    let headers = get_headers("/api/avatars/abc").await;

    assert_eq!(headers[CACHE_CONTROL], "public, max-age=60");
    assert_eq!(headers[ETAG], "\"v1\"");
    assert_eq!(headers[LAST_MODIFIED], "Mon, 01 Jan 2024 00:00:00 GMT");
    assert!(!headers.contains_key(SERVER));
}

#[tokio::test]
async fn a_failed_avatar_serve_is_uncacheable() {
    let headers = get_headers("/api/avatars/gone/abc").await;

    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert!(!headers.contains_key(ETAG));
}

#[tokio::test]
async fn a_page_keeps_its_own_content_security_policy() {
    assert_eq!(
        get_headers("/page").await[CONTENT_SECURITY_POLICY],
        "default-src 'self'"
    );
}

#[tokio::test]
async fn a_response_keeps_a_referrer_policy_of_its_own() {
    async fn redirect() -> Response {
        ([("referrer-policy", "no-referrer")], "").into_response()
    }
    let headers = Router::new()
        .route("/api/oauth/authorize", get(redirect))
        .layer(from_fn(secure_response))
        .oneshot(
            Request::get("/api/oauth/authorize")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .headers()
        .clone();

    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers[CACHE_CONTROL], "no-store");
}
