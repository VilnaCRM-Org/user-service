use std::time::Duration;

use axum::body::Body;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

use super::*;

fn app(metrics: &Arc<PrometheusMetrics>) -> Router {
    let shared: Arc<dyn Metrics> = Arc::<PrometheusMetrics>::clone(metrics);
    Router::new()
        .route("/items/{id}", get(|| std::future::ready("item")))
        .route("/ping", get(|| std::future::ready("pong")))
        .route("/api/health", get(|| std::future::ready("")))
        .route("/slow", get(|| tokio::time::sleep(Duration::from_secs(30))))
        .layer(from_fn_with_state(shared, record_requests))
}

async fn send(router: Router, method: &str, path: &str) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    router.oneshot(request).await.unwrap()
}

fn lines<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    text.lines()
        .filter(|line| line.starts_with(prefix))
        .collect()
}

const COUNT: &str = "http_server_request_duration_seconds_count";
const ACTIVE: &str = "http_server_active_requests{";

#[tokio::test]
async fn records_the_route_template_and_no_request_stays_active() {
    let metrics = Arc::default();

    send(app(&metrics), "GET", "/items/1").await;
    send(app(&metrics), "GET", "/items/2").await;

    let text = metrics.render();
    assert_eq!(
        lines(&text, COUNT),
        [format!(
            "{COUNT}{{http_request_method=\"GET\",http_route=\"/items/{{id}}\",http_response_status_code=\"200\"}} 2"
        )]
    );
    assert_eq!(
        lines(&text, ACTIVE),
        [format!("{ACTIVE}http_request_method=\"GET\"}} 0")]
    );
}

#[tokio::test]
async fn the_probe_routes_are_not_measured() {
    let metrics = Arc::default();

    send(app(&metrics), "GET", "/ping").await;
    send(app(&metrics), "GET", "/api/health").await;

    let text = metrics.render();
    assert_eq!(lines(&text, COUNT), Vec::<&str>::new(), "{text}");
    assert_eq!(lines(&text, ACTIVE), Vec::<&str>::new(), "{text}");
}

#[tokio::test]
async fn unmatched_paths_and_unknown_methods_add_no_series() {
    let metrics = Arc::default();

    for number in 0..1000 {
        send(app(&metrics), "GET", &format!("/nowhere/{number}")).await;
    }
    send(app(&metrics), "BREW", "/nowhere").await;
    send(app(&metrics), "PURGE", "/nowhere").await;

    let text = metrics.render();
    let counts = lines(&text, COUNT);
    assert_eq!(counts.len(), 2, "{counts:?}");
    assert!(
        counts
            .iter()
            .all(|line| line.contains("http_route=\"unmatched\""))
    );
    assert!(counts[0].ends_with(" 1000"), "{counts:?}");
    assert!(counts[1].contains("\"_OTHER\""), "{counts:?}");
}

#[test]
fn every_standard_method_keeps_its_name() {
    for name in [
        "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "CONNECT", "TRACE",
    ] {
        assert_eq!(method_label(&name.parse().unwrap()), name);
    }
}

#[tokio::test(start_paused = true)]
async fn a_request_that_is_given_up_is_no_longer_active() {
    let metrics = Arc::default();
    let request = send(app(&metrics), "GET", "/slow");

    let given_up = tokio::time::timeout(Duration::from_secs(1), request).await;

    assert!(given_up.is_err());
    let text = metrics.render();
    assert_eq!(
        lines(&text, ACTIVE),
        [format!("{ACTIVE}http_request_method=\"GET\"}} 0")]
    );
    assert_eq!(lines(&text, COUNT), Vec::<&str>::new());
}

#[tokio::test]
async fn the_management_router_serves_the_exposition_and_nothing_else() {
    let metrics: Arc<PrometheusMetrics> = Arc::default();

    let found = send(management_router(Arc::clone(&metrics)), "GET", "/metrics").await;
    let missing = send(management_router(Arc::clone(&metrics)), "GET", "/ping").await;

    assert_eq!(found.status(), StatusCode::OK);
    assert_eq!(found.headers()[header::CONTENT_TYPE], CONTENT_TYPE);
    let body = found.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, metrics.render().as_bytes());
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
