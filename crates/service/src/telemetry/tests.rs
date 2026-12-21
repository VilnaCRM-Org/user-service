use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use shared_domain::{Counter, Metrics as _};
use shared_infrastructure::telemetry::PrometheusMetrics;
use tower::ServiceExt as _;

use super::{METRICS_CONTENT_TYPE, init, management_router};

async fn get(path: &str, metrics: &Arc<PrometheusMetrics>) -> (StatusCode, String, String) {
    let response = management_router(Arc::clone(metrics))
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get("content-type")
        .map_or_default(|value| value.to_str().unwrap().to_owned());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        String::from_utf8(body.to_vec()).unwrap(),
    )
}

#[tokio::test]
async fn serves_the_registry_as_prometheus_text() {
    let metrics = Arc::new(PrometheusMetrics::new());
    metrics.increment(Counter::UsersRegistered, &[]);

    let (status, content_type, body) = get("/metrics", &metrics).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type, METRICS_CONTENT_TYPE);
    assert!(body.contains("user_service_users_registered_total 1\n"));
    assert!(body.contains("# TYPE user_service_outbox_pending gauge"));
}

#[tokio::test]
async fn serves_nothing_but_the_metrics() {
    let metrics = Arc::new(PrometheusMetrics::new());

    for path in ["/", "/ping", "/api/health", "/api/users"] {
        assert_eq!(get(path, &metrics).await.0, StatusCode::NOT_FOUND, "{path}");
    }
}

#[test]
fn refuses_invalid_directives() {
    assert!(init("=nonsense=[", std::io::sink).is_err());
}
