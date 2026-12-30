use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::routing::{get, post};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_application::rate_limit::{InMemoryBuckets, NoPendingSessions};
use shared_domain::Clock;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::clock::FakeClock;
use test_support::log::LogRecorder;
use tower::ServiceExt as _;
use user_domain::access_token::{AccessTokenRejection, AccessTokenVerifier, Principal};

use super::{RateLimitState, VerifiedSubject, gate, limit_rate, limits, retry_seconds};
use crate::config::limits::{LIMITER_NAMES, Limiter, RateLimitsSettings};
use crate::config::read::RateLimit;
use crate::http::client_address::ClientAddress;

#[derive(Debug)]
struct Down;

#[async_trait::async_trait]
impl TokenBucketStore for Down {
    async fn consume(
        &self,
        _key: &str,
        _spec: BucketSpec,
        _now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_millis(2500),
        })
    }
}

/// Accepts `good-<subject>` as the access token of `<subject>`; every other token is rejected.
#[derive(Debug)]
struct Verifier;

impl AccessTokenVerifier for Verifier {
    fn verify(&self, token: &str) -> Result<Principal, AccessTokenRejection> {
        token
            .strip_prefix("good-")
            .map_or(Err(AccessTokenRejection::Invalid), |subject| {
                Ok(Principal::new(
                    subject.to_owned(),
                    None,
                    vec!["ROLE_USER".to_owned()],
                ))
            })
    }
}

/// Remembers the storage keys that were asked for.
#[derive(Debug, Default)]
struct Recording {
    inner: InMemoryBuckets,
    keys: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl TokenBucketStore for Recording {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.keys.lock().unwrap().push(key.to_owned());
        self.inner.consume(key, spec, now).await
    }
}

fn settings(max_requests: u32) -> RateLimitsSettings {
    RateLimitsSettings(
        LIMITER_NAMES
            .iter()
            .map(|name| Limiter {
                name,
                limit: RateLimit {
                    max_requests,
                    interval: Duration::from_secs(60),
                },
            })
            .collect(),
    )
}

async fn reset() -> &'static str {
    "reset"
}

async fn echo(body: String) -> String {
    body
}

async fn health() -> &'static str {
    "ok"
}

fn app(store: Arc<dyn TokenBucketStore>, max_requests: u32, max_body: usize) -> Router {
    app_counted(
        store,
        max_requests,
        max_body,
        Arc::new(PrometheusMetrics::new()),
    )
}

fn app_counted(
    store: Arc<dyn TokenBucketStore>,
    max_requests: u32,
    max_body: usize,
    metrics: Arc<PrometheusMetrics>,
) -> Router {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000_000))
            .unwrap(),
    ));
    let state = RateLimitState {
        gate: Arc::new(
            gate(
                store,
                clock,
                &settings(max_requests),
                Arc::new(Verifier),
                Arc::new(NoPendingSessions),
            )
            .unwrap(),
        ),
        max_body,
        metrics,
    };
    Router::new()
        .route("/api/reset-password", post(reset))
        .route("/api/graphql", post(echo))
        .route("/api/signout", post(reset))
        .route("/health", get(health))
        .route("/api/health", get(health))
        .layer(axum::middleware::from_fn_with_state(state, limit_rate))
}

fn request(method: Method, path: &str, body: &str) -> Request {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    request
        .extensions_mut()
        .insert(ClientAddress(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))));
    request
}

async fn send(app: &Router, request: Request) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn the_request_after_the_limit_is_a_429_problem_with_a_retry_after() {
    let (recorder, _guard) = LogRecorder::install();
    let metrics = Arc::new(PrometheusMetrics::new());
    let app = app_counted(
        Arc::new(InMemoryBuckets::new()),
        2,
        1024,
        Arc::clone(&metrics),
    );

    let first = send(&app, request(Method::POST, "/api/reset-password", "")).await;
    let second = send(&app, request(Method::POST, "/api/reset-password", "")).await;
    let third = send(&app, request(Method::POST, "/api/reset-password", "")).await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(third.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(third.1[header::RETRY_AFTER], "30");
    assert_eq!(third.1[header::CONTENT_TYPE], "application/problem+json");
    assert!(!third.1.contains_key("x-ratelimit-limit"));
    let problem: Value = serde_json::from_str(&third.2).unwrap();
    assert_eq!(problem["type"], "/errors/429");
    assert_eq!(problem["title"], "Too Many Requests");
    assert_eq!(
        problem["detail"],
        "Rate limit exceeded. Please try again later."
    );
    assert_eq!(problem["status"], 429);
    let lines = recorder.lines();
    let warning = lines
        .iter()
        .find(|line| line.message == "Rate limit exceeded")
        .unwrap();
    assert_eq!(warning.field("limiter"), Some("password_reset_ip"));
    assert_eq!(warning.field("endpoint"), Some("/api/reset-password"));
    assert!(
        metrics.render().contains(
            "\nuser_service_rate_limit_rejections_total{limiter=\"password_reset_ip\"} 1\n"
        )
    );
}

fn bearer(path: &str, token: &str) -> Request {
    let mut request = request(Method::POST, path, "");
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    request
}

#[test]
fn the_identity_is_the_subject_of_a_verified_token_and_nobody_otherwise() {
    use shared_application::rate_limit::BearerIdentity as _;
    let identity = VerifiedSubject(Arc::new(Verifier));

    assert_eq!(identity.subject("good-user-1").as_deref(), Some("user-1"));
    assert_eq!(identity.subject("forged"), None);
}

#[tokio::test]
async fn an_authenticated_caller_is_limited_by_its_subject_and_by_the_authenticated_bucket() {
    let store = Arc::new(Recording::default());
    let recording = Arc::clone(&store);
    let app = app(recording, 1, 1024);

    let alice = send(&app, bearer("/api/signout", "good-alice")).await;
    let alice_again = send(&app, bearer("/api/signout", "good-alice")).await;
    let anonymous = send(&app, request(Method::POST, "/api/signout", "")).await;
    let forged = send(&app, bearer("/api/signout", "forged")).await;

    assert_eq!(alice.0, StatusCode::OK);
    assert_eq!(alice_again.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(anonymous.0, StatusCode::OK);
    assert_eq!(forged.0, StatusCode::TOO_MANY_REQUESTS);
    let keys = store.keys.lock().unwrap().join(" ");
    assert!(keys.contains("signout:user:alice"), "{keys}");
    assert!(keys.contains("global_api_authenticated:"), "{keys}");
    assert!(keys.contains("global_api_anonymous:"), "{keys}");
    assert!(!keys.contains("forged"), "{keys}");
}

fn with_cookies(lines: &[&str]) -> Request {
    let mut request = request(Method::POST, "/api/signout", "");
    for line in lines {
        request
            .headers_mut()
            .append(header::COOKIE, line.parse().unwrap());
    }
    request
}

#[tokio::test]
async fn the_auth_cookie_in_a_second_cookie_header_names_the_same_subject() {
    let one = keys_of(with_cookies(&["__Host-auth_token=good-alice"])).await;
    let two = keys_of(with_cookies(&[
        "theme=dark",
        "__Host-auth_token=good-alice",
    ]))
    .await;

    assert!(one.contains("signout:user:alice"), "{one}");
    assert!(two.contains("signout:user:alice"), "{two}");
}

#[tokio::test]
async fn a_subject_limiter_without_a_subject_is_keyed_by_the_client_address() {
    let keys = keys_of(with_cookies(&["__Host-auth_token=forged"])).await;

    assert!(keys.contains("signout:ip:203.0.113.7"), "{keys}");
}

#[tokio::test]
async fn a_path_outside_the_api_is_not_limited() {
    let app = app(Arc::new(InMemoryBuckets::new()), 1, 1024);

    for _ in 0..3 {
        assert_eq!(
            send(&app, request(Method::GET, "/health", "")).await.0,
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn an_unreachable_store_is_a_503_problem_with_the_retry_hint_of_the_store() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let app = app_counted(Arc::new(Down), 1, 1024, Arc::clone(&metrics));

    let (status, headers, body) =
        send(&app, request(Method::POST, "/api/reset-password", "")).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers[header::RETRY_AFTER], "3");
    let problem: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(problem["status"], 503);
    assert!(
        metrics
            .render()
            .contains("\nuser_service_rate_limit_store_failures_total 1\n")
    );
}

#[tokio::test]
async fn the_health_check_is_answered_when_the_store_of_the_buckets_is_down() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let app = app_counted(Arc::new(Down), 1, 1024, Arc::clone(&metrics));

    let (status, _headers, body) = send(&app, request(Method::GET, "/api/health", "")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "ok");
    assert!(
        metrics
            .render()
            .contains("\nuser_service_rate_limit_store_failures_total 1\n")
    );
}

#[tokio::test]
async fn the_body_of_a_graphql_request_is_read_for_the_limiters_and_handed_on_whole() {
    let app = app(Arc::new(InMemoryBuckets::new()), 100, 1024);
    let document = r#"{"query":"mutation { createUser(input: {}) { id } }"}"#;

    let (status, _headers, echoed) =
        send(&app, request(Method::POST, "/api/graphql", document)).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(echoed, document);
}

#[tokio::test]
async fn a_graphql_mutation_is_limited_by_its_own_limiter() {
    let app = app(Arc::new(InMemoryBuckets::new()), 1, 1024);
    let document = r#"{"query":"mutation { createUser(input: {}) { id } }"}"#;

    let first = send(&app, request(Method::POST, "/api/graphql", document)).await;
    let second = send(&app, request(Method::POST, "/api/graphql", document)).await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_body_above_the_limit_that_a_limiter_must_read_is_a_413() {
    let app = app(Arc::new(InMemoryBuckets::new()), 100, 8);

    let (status, _headers, _body) = send(
        &app,
        request(
            Method::POST,
            "/api/graphql",
            r#"{"query":"mutation { x }"}"#,
        ),
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_request_without_a_client_address_is_counted_for_the_unspecified_one() {
    let app = app(Arc::new(InMemoryBuckets::new()), 1, 1024);
    let without = || {
        Request::builder()
            .method(Method::POST)
            .uri("/api/reset-password")
            .body(Body::empty())
            .unwrap()
    };

    assert_eq!(send(&app, without()).await.0, StatusCode::OK);
    assert_eq!(send(&app, without()).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[test]
fn the_retry_after_is_whole_seconds_rounded_up_and_at_least_one() {
    assert_eq!(retry_seconds(Duration::ZERO), 1);
    assert_eq!(retry_seconds(Duration::from_millis(1)), 1);
    assert_eq!(retry_seconds(Duration::from_millis(1001)), 2);
    assert_eq!(retry_seconds(Duration::from_secs(30)), 30);
}

#[test]
fn a_settings_group_that_lacks_a_limiter_is_refused() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(UNIX_EPOCH));
    let empty = RateLimitsSettings(Vec::new());

    let built = gate(
        Arc::new(InMemoryBuckets::new()),
        clock,
        &empty,
        Arc::new(Verifier),
        Arc::new(NoPendingSessions),
    );

    assert!(built.is_err());
}

/// The mutations of the contract snapshot that no limiter of their own watches: the API Platform
/// resources that the PHP service never throttled either.
const UNTHROTTLED: [&str; 6] = [
    "updateEmptyResponse",
    "deleteEmptyResponse",
    "createEmptyResponse",
    "updateHealthCheck",
    "deleteHealthCheck",
    "createHealthCheck",
];

fn snapshot_mutations() -> Vec<String> {
    include_str!("../../../../../.github/graphql-spec/spec")
        .lines()
        .skip_while(|line| *line != "type Mutation {")
        .skip(1)
        .take_while(|line| *line != "}")
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| !line.starts_with(' ') && !line.starts_with('"'))
        .filter_map(|line| line.split_once('(').map(|(name, _rest)| name.to_owned()))
        .collect()
}

#[test]
fn every_mutation_of_the_contract_is_throttled_or_listed_as_unthrottled() {
    use shared_application::rate_limit::graphql::THROTTLED_MUTATIONS;

    let mutations = snapshot_mutations();

    assert!(mutations.len() > 30);
    for mutation in &mutations {
        assert!(
            THROTTLED_MUTATIONS.contains(&mutation.as_str())
                || UNTHROTTLED.contains(&mutation.as_str()),
            "{mutation} is neither throttled nor listed as unthrottled"
        );
    }
    for throttled in THROTTLED_MUTATIONS {
        assert!(
            mutations.iter().any(|mutation| mutation == throttled),
            "{throttled} is not in the contract"
        );
    }
}

#[test]
fn the_limiters_of_the_catalogue_are_those_of_the_configuration() {
    use shared_application::rate_limit::catalogue::{LIMITERS, find};

    let mut configured: Vec<&str> = LIMITER_NAMES.to_vec();
    configured.push("refresh_token");
    configured.sort_unstable();
    let mut catalogued: Vec<&str> = LIMITERS.iter().map(|limiter| limiter.name).collect();
    catalogued.sort_unstable();

    assert_eq!(configured, catalogued);
    for name in LIMITER_NAMES {
        let limiter = find(name).unwrap();
        assert_eq!(
            limiter.max_requests_variable(),
            format!("{}_RATE_LIMIT_MAX_REQUESTS", name.to_uppercase())
        );
        assert_eq!(
            limiter.interval_variable(),
            format!("{}_RATE_LIMIT_INTERVAL", name.to_uppercase())
        );
    }
}

#[test]
fn refresh_token_borrows_the_limit_of_oauth_token() {
    let mut configured = settings(5);
    for limiter in &mut configured.0 {
        if limiter.name == "oauth_token" {
            limiter.limit.max_requests = 1;
        }
    }

    let found = limits(&configured);

    assert_eq!(found["oauth_token"].max_requests, 1);
    assert_eq!(found["refresh_token"], found["oauth_token"]);
    assert_eq!(found["signin_ip"].max_requests, 5);
    assert_eq!(found.len(), 31);
}

async fn keys_of(request: Request) -> String {
    let store = Arc::new(Recording::default());
    let app = app(Arc::<Recording>::clone(&store), 100, 1024);

    let (status, _headers, _body) = send(&app, request).await;

    assert_eq!(status, StatusCode::OK);
    store.keys.lock().unwrap().join(" ")
}

#[tokio::test]
async fn the_buckets_of_an_address_are_keyed_by_the_address_of_the_client() {
    let known = keys_of(request(Method::POST, "/api/reset-password", "")).await;
    let unknown = keys_of(
        Request::builder()
            .method(Method::POST)
            .uri("/api/reset-password")
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    assert!(known.contains("203.0.113.7"), "{known}");
    assert!(!known.contains("0.0.0.0"), "{known}");
    assert!(unknown.contains("0.0.0.0"), "{unknown}");
}

#[tokio::test]
async fn the_body_of_a_post_to_another_path_is_not_read() {
    let app = app(Arc::new(InMemoryBuckets::new()), 100, 8);

    let (status, _headers, _body) = send(
        &app,
        request(
            Method::POST,
            "/api/reset-password",
            "a body that is much longer than eight bytes",
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_client_that_used_up_its_signup_mails_is_told_so_by_a_code() {
    let app = app(Arc::new(InMemoryBuckets::new()), 1, 1024);
    let sign_up = r#"{"query":"mutation { createUser(input: {}) { user { id } } }"}"#;
    let resend =
        r#"{"query":"mutation { resendEmailToUser(input: {id: \"u-1\"}) { user { id } } }"}"#;

    let first = send(&app, request(Method::POST, "/api/graphql", sign_up)).await;
    let refused = send(&app, request(Method::POST, "/api/graphql", resend)).await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(refused.0, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.1.contains_key(header::RETRY_AFTER));
    let problem: Value = serde_json::from_str(&refused.2).unwrap();
    assert_eq!(problem["code"], "SIGNUP_CLIENT_LIMIT_REACHED");
}

#[tokio::test]
async fn the_url_of_a_json_request_hides_no_mutation_from_the_limiters() {
    let app = app(Arc::new(InMemoryBuckets::new()), 1, 1024);
    let path = "/api/graphql?operationName=Other&query=%7B__typename%7D";
    let sign_up = r#"{"query":"mutation { createUser(input: {}) { user { id } } }"}"#;
    let resend =
        r#"{"query":"mutation { resendEmailToUser(input: {id: \"u-1\"}) { user { id } } }"}"#;

    let first = send(&app, request(Method::POST, path, sign_up)).await;
    let refused = send(&app, request(Method::POST, path, resend)).await;

    assert_eq!(first.0, StatusCode::OK);
    let problem: Value = serde_json::from_str(&refused.2).unwrap();
    assert_eq!(problem["code"], "SIGNUP_CLIENT_LIMIT_REACHED");
}
