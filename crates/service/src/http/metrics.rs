//! The RED metrics of the HTTP server and the management router that exposes them.

use std::sync::Arc;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::get;
use shared_domain::{Gauge, Histogram, Label, Metrics};
use shared_infrastructure::telemetry::prometheus::PrometheusMetrics;
use tokio::time::Instant;

use crate::http::trace::UNMATCHED;

/// Content type of the Prometheus text exposition.
const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Probe routes: they are called every few seconds and would hide the traffic of the service.
const UNMEASURED: [&str; 2] = ["/ping", "/api/health"];

/// Method label of a method outside the HTTP standard: a caller must not create series.
const OTHER_METHOD: &str = "_OTHER";

/// The router of the management listener: `GET /metrics` and nothing else.
///
/// It is served on its own port and never merged into the public router, so the metrics are not
/// reachable through the routes of the gateway and are not part of the API contract.
pub fn management_router(metrics: Arc<PrometheusMetrics>) -> Router {
    Router::new()
        .route("/metrics", get(exposition))
        .with_state(metrics)
}

async fn exposition(
    State(metrics): State<Arc<PrometheusMetrics>>,
) -> ([(header::HeaderName, &'static str); 1], String) {
    ([(header::CONTENT_TYPE, CONTENT_TYPE)], metrics.render())
}

fn method_label(method: &Method) -> &'static str {
    [
        Method::GET,
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
        Method::OPTIONS,
        Method::CONNECT,
        Method::TRACE,
    ]
    .iter()
    .position(|known| known == method)
    .and_then(|index| {
        [
            "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "CONNECT", "TRACE",
        ]
        .get(index)
        .copied()
    })
    .unwrap_or(OTHER_METHOD)
}

/// Counts a request as active until it is dropped, also when the client goes away first.
struct Active {
    metrics: Arc<dyn Metrics>,
    method: &'static str,
}

impl Active {
    fn start(metrics: Arc<dyn Metrics>, method: &'static str) -> Self {
        metrics.add(Gauge::HttpActiveRequests, &[(Label::Method, method)], 1.0);
        Self { metrics, method }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        let labels = [(Label::Method, self.method)];
        self.metrics.add(Gauge::HttpActiveRequests, &labels, -1.0);
    }
}

/// Records the duration of every request by method, route template and status code, and the
/// number of requests in progress. The probe routes are left out.
pub async fn record_requests(
    State(metrics): State<Arc<dyn Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or(UNMATCHED, MatchedPath::as_str)
        .to_owned();
    if UNMEASURED.contains(&route.as_str()) {
        return next.run(request).await;
    }
    let method = method_label(request.method());
    let _active = Active::start(Arc::clone(&metrics), method);
    let started = Instant::now();
    let response = next.run(request).await;
    let status = response.status();
    let labels = [
        (Label::Method, method),
        (Label::Route, route.as_str()),
        (Label::StatusCode, status.as_str()),
    ];
    let elapsed = started.elapsed().as_secs_f64();
    metrics.observe(Histogram::HttpRequestDuration, &labels, elapsed);
    response
}

#[cfg(test)]
mod tests;
