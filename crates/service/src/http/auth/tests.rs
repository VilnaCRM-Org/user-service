use axum::Router;
use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::{Value, json};
use tower::ServiceExt as _;
use user_domain::access_token::AccessTokenRejection;

use super::*;

/// Accepts the tokens `user`, `service` and `other-service`, and rejects every other one.
#[derive(Debug)]
struct StubVerifier;

impl AccessTokenVerifier for StubVerifier {
    fn verify(&self, token: &str) -> Result<Principal, AccessTokenRejection> {
        let (subject, role) = match token {
            "user" => ("user-1", ROLE_USER),
            "service" => ("service-1", ROLE_SERVICE),
            _ => return Err(AccessTokenRejection::Invalid),
        };
        Ok(Principal::new(
            subject.to_owned(),
            Some("session-1".to_owned()),
            vec![role.to_owned()],
        ))
    }
}

/// Answers the subject of the principal that reached it, or `anonymous`.
async fn who(request: Request<Body>) -> String {
    request.extensions().get::<Principal>().map_or_else(
        || "anonymous".to_owned(),
        |principal| principal.subject().to_owned(),
    )
}

fn app() -> Router {
    let verifier: Arc<dyn AccessTokenVerifier> = Arc::new(StubVerifier);
    Router::new()
        .fallback(who)
        .layer(axum::middleware::from_fn_with_state(verifier, authenticate))
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

async fn send(request: Request<Body>) -> Answer {
    let response = app().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

fn request(method: &str, path: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).unwrap()
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[rstest]
#[case("POST", "/api/users", Access::Public)]
#[case("GET", "/api/users", Access::Role(ROLE_USER))]
#[case("PATCH", "/api/users/confirm", Access::Public)]
#[case("GET", "/api/users/confirm", Access::Role(ROLE_USER))]
#[case("PATCH", "/api/users/some-id", Access::Role(ROLE_USER))]
#[case("POST", "/api/users/batch", Access::Role(ROLE_SERVICE))]
#[case("GET", "/api/users/batch", Access::Role(ROLE_USER))]
#[case("POST", "/api/reset-password", Access::Public)]
#[case("POST", "/api/reset-password/confirm", Access::Public)]
#[case("GET", "/api/auth/social/github", Access::Public)]
#[case("POST", "/api/signin", Access::Public)]
#[case("POST", "/api/signin/2fa", Access::Public)]
#[case("POST", "/api/passkeys/signup/options", Access::Public)]
#[case("POST", "/api/passkeys/signin/complete", Access::Public)]
#[case("GET", "/api/passkeys/signin/complete", Access::Role(ROLE_USER))]
#[case("POST", "/api/passkeys/other/options", Access::Role(ROLE_USER))]
#[case("POST", "/api/passkeys/signup/other", Access::Role(ROLE_USER))]
#[case("POST", "/api/passkeys/signup", Access::Role(ROLE_USER))]
#[case("POST", "/api/token", Access::Public)]
#[case("POST", "/api/oauth/token", Access::Public)]
#[case("GET", "/api/docs", Access::Public)]
#[case("GET", "/api/docs/openapi.json", Access::Public)]
#[case("GET", "/api/avatars/abc.png", Access::Public)]
#[case("DELETE", "/api/avatars/abc.png", Access::Role(ROLE_USER))]
#[case("GET", "/api/health", Access::Public)]
#[case("GET", "/api/.well-known/jwks.json", Access::Public)]
#[case("GET", "/healthz", Access::Public)]
#[case("GET", "/ping", Access::Public)]
#[case("POST", "/api/graphql", Access::Public)]
#[case("GET", "/api/graphql", Access::Public)]
#[case("GET", "/api/anything", Access::Role(ROLE_USER))]
#[case("GET", "/authorize", Access::Authenticated)]
#[case("GET", "/metrics", Access::Public)]
fn the_access_control_list_decides_what_a_path_requires(
    #[case] method: &str,
    #[case] path: &str,
    #[case] expected: Access,
) {
    assert_eq!(required(&method.parse::<Method>().unwrap(), path), expected);
}

#[rstest]
#[case("POST", "/api/users", true)]
#[case("GET", "/api/users", false)]
#[case("POST", "/api/signin", true)]
#[case("GET", "/api/auth/social/github", false)]
#[case("GET", "/api/avatars/abc.png", false)]
#[case("POST", "/api/graphql", false)]
#[case("GET", "/api/health", true)]
#[case("GET", "/healthz", true)]
#[case("GET", "/ping", true)]
#[case("GET", "/version.json", true)]
#[case("GET", "/version.json/x", false)]
#[case("POST", "/api/passkeys/signin/options", true)]
#[case("GET", "/api/users/me", false)]
#[case("PATCH", "/api/users/confirm", true)]
#[case("PATCH", "/api/users/some-id", false)]
fn only_the_public_entry_points_skip_authentication(
    #[case] method: &str,
    #[case] path: &str,
    #[case] skipped: bool,
) {
    assert_eq!(
        skips_authentication(&method.parse::<Method>().unwrap(), path),
        skipped
    );
}

#[tokio::test]
async fn a_request_without_a_token_to_a_protected_path_is_a_401_problem() {
    let answer = send(request("GET", "/api/users", &[])).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(answer.headers[CONTENT_TYPE], "application/problem+json");
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Unauthorized",
            "status": 401,
            "detail": "Authentication required."
        })
    );
}

#[tokio::test]
async fn a_valid_bearer_reaches_the_handler_as_a_principal() {
    let answer = send(request(
        "GET",
        "/api/users",
        &[(AUTHORIZATION.as_str(), &bearer("user"))],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body, "user-1");
}

#[tokio::test]
async fn a_valid_cookie_authenticates_when_there_is_no_bearer() {
    let answer = send(request(
        "GET",
        "/api/users",
        &[(COOKIE.as_str(), "__Host-auth_token=user")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body, "user-1");
}

#[tokio::test]
async fn the_bearer_wins_over_the_cookie() {
    let headers = [
        (AUTHORIZATION.as_str(), "Bearer service"),
        (COOKIE.as_str(), "__Host-auth_token=user"),
    ];

    let answer = send(request("POST", "/api/graphql", &headers)).await;

    assert_eq!(answer.body, "service-1");
}

#[tokio::test]
async fn an_invalid_bearer_is_not_rescued_by_a_valid_cookie() {
    let headers = [
        (AUTHORIZATION.as_str(), "Bearer wrong"),
        (COOKIE.as_str(), "__Host-auth_token=user"),
    ];

    let answer = send(request("GET", "/api/users", &headers)).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

#[rstest]
#[case::empty_bearer("Bearer ")]
#[case::other_scheme("Basic dXNlcjpwYXNz")]
#[case::lower_case_scheme("bearer user")]
#[tokio::test]
async fn a_header_that_is_no_bearer_leaves_the_cookie_to_decide(#[case] authorization: &str) {
    let headers = [
        (AUTHORIZATION.as_str(), authorization),
        (COOKIE.as_str(), "theme=dark; __Host-auth_token=user"),
    ];

    let answer = send(request("GET", "/api/users", &headers)).await;

    assert_eq!(answer.body, "user-1");
}

#[tokio::test]
async fn a_bearer_with_an_extra_space_is_a_wrong_token() {
    let answer = send(request(
        "GET",
        "/api/users",
        &[(AUTHORIZATION.as_str(), "Bearer  user")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

#[rstest]
#[case::empty("__Host-auth_token=")]
#[case::other_cookie("session=user")]
#[case::no_pair("__Host-auth_token")]
#[tokio::test]
async fn a_cookie_without_a_token_is_no_token(#[case] cookie: &str) {
    let answer = send(request("GET", "/api/users", &[(COOKIE.as_str(), cookie)])).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_wrong_token_is_a_401_even_where_a_role_is_not_required() {
    let answer = send(request(
        "POST",
        "/api/graphql",
        &[(AUTHORIZATION.as_str(), "Bearer wrong")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn a_public_entry_point_never_looks_at_the_token() {
    let answer = send(request(
        "POST",
        "/api/signin",
        &[(AUTHORIZATION.as_str(), "Bearer wrong")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body, "anonymous");
}

#[tokio::test]
async fn liveness_ignores_a_stale_token() {
    let answer = send(request(
        "GET",
        "/ping",
        &[(AUTHORIZATION.as_str(), "Bearer wrong")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::OK);
}

#[tokio::test]
async fn an_open_path_without_a_token_is_anonymous() {
    let answer = send(request("POST", "/api/graphql", &[])).await;

    assert_eq!(answer.body, "anonymous");
}

#[tokio::test]
async fn a_user_is_refused_the_batch_with_a_403_problem() {
    let answer = send(request(
        "POST",
        "/api/users/batch",
        &[(AUTHORIZATION.as_str(), "Bearer user")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.headers[CONTENT_TYPE], "application/problem+json");
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["status"], 403);
    assert_eq!(body["detail"], "Access Denied.");
}

#[tokio::test]
async fn a_service_may_call_the_batch() {
    let answer = send(request(
        "POST",
        "/api/users/batch",
        &[(AUTHORIZATION.as_str(), "Bearer service")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::OK);
}

#[tokio::test]
async fn a_service_token_reaches_the_user_paths_only_with_the_user_role() {
    let answer = send(request(
        "GET",
        "/api/users",
        &[(AUTHORIZATION.as_str(), "Bearer service")],
    ))
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_authorize_path_needs_any_authenticated_caller() {
    let anonymous = send(request("GET", "/authorize", &[])).await;
    let service = send(request(
        "GET",
        "/authorize",
        &[(AUTHORIZATION.as_str(), "Bearer service")],
    ))
    .await;

    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(service.status, StatusCode::OK);
}

#[tokio::test]
async fn the_extractor_gives_the_verified_principal() {
    async fn handler(Authenticated(principal): Authenticated) -> String {
        principal.subject().to_owned()
    }
    let router = Router::new().route("/me", axum::routing::get(handler));
    let verifier: Arc<dyn AccessTokenVerifier> = Arc::new(StubVerifier);
    let router = router.layer(axum::middleware::from_fn_with_state(verifier, authenticate));

    let answer = router
        .oneshot(request(
            "GET",
            "/me",
            &[(AUTHORIZATION.as_str(), "Bearer user")],
        ))
        .await
        .unwrap();

    assert_eq!(answer.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_extractor_answers_401_when_nobody_is_authenticated() {
    async fn handler(Authenticated(principal): Authenticated) -> String {
        principal.subject().to_owned()
    }
    let router = Router::new().route("/me", axum::routing::get(handler));

    let answer = router.oneshot(request("GET", "/me", &[])).await.unwrap();

    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers()[WWW_AUTHENTICATE], "Bearer");
}
