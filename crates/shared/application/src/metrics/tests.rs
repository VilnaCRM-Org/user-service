use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use rstest::rstest;
use shared_domain::{Counter, Gauge, Label, Metrics};
use tower::ServiceExt as _;

use super::{count_requests, status_class};

type Recorded = Vec<(Counter, Vec<(Label, String)>)>;

#[derive(Debug, Default)]
struct Recorder(Mutex<Recorded>);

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

async fn send(method: &str, uri: &str) -> Recorded {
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
    recorder
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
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
                labels(&[(Label::Endpoint, "/api/users/{id}"), (Label::Status, "2xx")])
            ),
        ]
    );
}

#[tokio::test]
async fn counts_a_client_error_by_its_status_class() {
    let recorded = send("POST", "/api/signin").await;

    assert_eq!(
        recorded.last().unwrap().1,
        labels(&[(Label::Endpoint, "/api/signin"), (Label::Status, "4xx")])
    );
}

#[rstest]
#[case::health_check("/api/health")]
#[case::outside_the_api("/ping")]
#[case::unmatched("/api/unknown")]
#[tokio::test]
async fn counts_nothing_else(#[case] uri: &str) {
    assert_eq!(send("GET", uri).await.len(), 0);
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
