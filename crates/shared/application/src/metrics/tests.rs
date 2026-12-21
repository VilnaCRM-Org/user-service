use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use rstest::rstest;
use shared_domain::{Counter, Gauge, Histogram, Label, Metrics};
use tower::ServiceExt as _;

use super::{count_requests, operation_label, status_class};

type Recorded = Vec<(Counter, Vec<(Label, String)>)>;
type Observed = Vec<(Histogram, Vec<(Label, String)>, f64)>;

#[derive(Debug, Default)]
struct Recorder(Mutex<Recorded>, Mutex<Observed>);

impl Metrics for Recorder {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        let labels = labels
            .iter()
            .map(|(label, value)| (*label, (*value).to_owned()))
            .collect();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((counter, labels));
    }

    fn set(&self, _gauge: Gauge, _value: f64) {}

    fn observe(&self, histogram: Histogram, labels: &[(Label, &str)], value: f64) {
        let labels = labels
            .iter()
            .map(|(label, value)| (*label, (*value).to_owned()))
            .collect();
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((histogram, labels, value));
    }
}

async fn user() -> &'static str {
    "user"
}

async fn refused() -> StatusCode {
    StatusCode::UNAUTHORIZED
}

async fn no_content() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn pong() -> &'static str {
    "pong"
}

async fn send_observed(method: &str, uri: &str) -> (Recorded, Observed) {
    let recorder = Arc::new(Recorder::default());
    let metrics: Arc<dyn Metrics> = Arc::<Recorder>::clone(&recorder);
    let router = Router::new()
        .route("/api/users/{id}", get(user))
        .route("/api/signin", post(refused))
        .route("/api/health", get(no_content))
        .route("/ping", get(pong))
        .layer(from_fn_with_state(metrics, count_requests));
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    router.oneshot(request).await.unwrap();
    let counted = recorder
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let timed = recorder
        .1
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    (counted, timed)
}

async fn send(method: &str, uri: &str) -> Recorded {
    send_observed(method, uri).await.0
}

fn labels(pairs: &[(Label, &str)]) -> Vec<(Label, String)> {
    pairs
        .iter()
        .map(|(label, value)| (*label, (*value).to_owned()))
        .collect()
}

#[tokio::test]
async fn counts_the_invocation_and_the_outcome_by_route_template() {
    let recorded = send("GET", "/api/users/8be90127-9840-4235-a6da-39b8debfb290").await;

    assert_eq!(
        recorded,
        [
            (
                Counter::EndpointInvocations,
                labels(&[
                    (Label::Endpoint, "/api/users/{id}"),
                    (Label::Operation, "get")
                ])
            ),
            (
                Counter::EndpointOperations,
                labels(&[
                    (Label::Endpoint, "/api/users/{id}"),
                    (Label::Operation, "get"),
                    (Label::Status, "2xx")
                ])
            ),
        ]
    );
}

#[tokio::test]
async fn counts_a_client_error_by_its_status_class() {
    let recorded = send("POST", "/api/signin").await;

    assert_eq!(
        recorded.last().unwrap().1,
        labels(&[
            (Label::Endpoint, "/api/signin"),
            (Label::Operation, "post"),
            (Label::Status, "4xx")
        ])
    );
}

#[tokio::test]
async fn observes_the_duration_by_route_template_method_and_status_class() {
    let (_recorded, observed) = send_observed("POST", "/api/signin").await;

    assert_eq!(observed.len(), 1);
    let (histogram, labels_seen, seconds) = &observed[0];
    assert_eq!(*histogram, Histogram::HttpRequestDuration);
    assert_eq!(
        *labels_seen,
        labels(&[
            (Label::Endpoint, "/api/signin"),
            (Label::Operation, "post"),
            (Label::Status, "4xx")
        ])
    );
    assert!(*seconds >= 0.0);
}

#[tokio::test(start_paused = true)]
async fn the_duration_is_the_time_the_handler_took() {
    let recorder = Arc::new(Recorder::default());
    let metrics: Arc<dyn Metrics> = Arc::<Recorder>::clone(&recorder);
    let router = Router::new()
        .route("/api/slow", get(slow))
        .layer(from_fn_with_state(metrics, count_requests));
    let request = Request::builder()
        .uri("/api/slow")
        .body(Body::empty())
        .unwrap();

    router.oneshot(request).await.unwrap();

    let seconds = recorder.1.lock().unwrap_or_else(PoisonError::into_inner)[0].2;
    assert!((seconds - 1.5).abs() < 0.001);
}

async fn slow() -> &'static str {
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    "slow"
}

#[rstest]
#[case::health_check("/api/health")]
#[case::outside_the_api("/ping")]
#[case::unmatched("/api/unknown")]
#[tokio::test]
async fn counts_nothing_else(#[case] uri: &str) {
    let (recorded, observed) = send_observed("GET", uri).await;
    assert_eq!(recorded.len(), 0);
    assert_eq!(observed.len(), 0);
}

#[rstest]
#[case(101, "1xx")]
#[case(204, "2xx")]
#[case(302, "3xx")]
#[case(429, "4xx")]
#[case(503, "5xx")]
fn names_the_status_class(#[case] status: u16, #[case] class: &str) {
    assert_eq!(status_class(StatusCode::from_u16(status).unwrap()), class);
}

#[rstest]
#[case("GET", "get")]
#[case("HEAD", "head")]
#[case("POST", "post")]
#[case("PUT", "put")]
#[case("PATCH", "patch")]
#[case("DELETE", "delete")]
#[case("OPTIONS", "options")]
#[case("TRACE", "other")]
#[case("CONNECT", "other")]
#[case("PURGE", "other")]
#[case("X-RANDOM-9f3a", "other")]
fn names_the_method_from_a_fixed_set(#[case] method: &str, #[case] label: &str) {
    let method = axum::http::Method::from_bytes(method.as_bytes()).unwrap();
    assert_eq!(operation_label(&method), label);
}

#[tokio::test]
async fn an_extension_method_is_counted_as_other() {
    let recorded = send("PURGE", "/api/users/8be90127-9840-4235-a6da-39b8debfb290").await;

    assert_eq!(
        recorded
            .iter()
            .map(|(_, labels)| labels.clone())
            .collect::<Vec<_>>(),
        [
            labels(&[
                (Label::Endpoint, "/api/users/{id}"),
                (Label::Operation, "other")
            ]),
            labels(&[
                (Label::Endpoint, "/api/users/{id}"),
                (Label::Operation, "other"),
                (Label::Status, "4xx")
            ]),
        ]
    );
}
