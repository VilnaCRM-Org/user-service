//! Logging and metrics: the JSON subscriber with its scrubber, the panic hook and the management
//! router that serves `/metrics` (AD-13, FR-18, FR-19).

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::routing::get;
use shared_domain::BoxError;
use shared_infrastructure::telemetry::{AUDIT_TARGET, JsonLines, PrometheusMetrics};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::JsonFields;

use crate::http::ping::ping;

/// Media type of the Prometheus text exposition.
pub const METRICS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Writes the `panic` entry. The hook runs on the panicking thread, so the entry is written
/// inside the request span and carries the request id.
fn log_panic(info: &std::panic::PanicHookInfo<'_>) {
    tracing::error!(panic = %info, "panic");
}

/// Installs the JSON subscriber on `writer` and the panic hook that writes the `panic` entry.
///
/// Every line is one JSON object (see [`JsonLines`]): the fields of the event flattened into it,
/// the innermost span as `span` and every open span, outermost first, as `spans`, so an entry of a
/// nested span inside a request still carries the request span and its request id, and the
/// `trace_id` of the request. A value under `email`, `password`, `token`, `code`, `secret` or
/// `authorization` is replaced and so is every e-mail address.
///
/// The level filter takes `tracing_subscriber::EnvFilter` directives. The audit channel is always
/// written at `INFO`, whatever the directives say.
///
/// # Errors
///
/// Returns an error when the directives are invalid or a subscriber is already installed.
pub fn init<W>(directives: &str, writer: W) -> Result<(), BoxError>
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    let filter =
        EnvFilter::try_new(directives)?.add_directive(format!("{AUDIT_TARGET}=info").parse()?);
    tracing_subscriber::fmt()
        .event_format(JsonLines)
        .fmt_fields(JsonFields::new())
        .with_env_filter(filter)
        .with_writer(writer)
        .try_init()?;
    std::panic::set_hook(Box::new(log_panic));
    Ok(())
}

/// The router of the management listener: `GET /metrics` and the liveness check `GET /healthz`,
/// which answers there also while the API listener takes no more connections.
///
/// It is served on its own port and never merged into the API router, so the metrics are not
/// reachable through the gateway routes and are not part of the `OpenAPI` contract.
pub fn management_router(metrics: Arc<PrometheusMetrics>) -> Router {
    Router::new()
        .route("/metrics", get(render_metrics))
        .route("/healthz", get(ping))
        .with_state(metrics)
}

async fn render_metrics(
    State(metrics): State<Arc<PrometheusMetrics>>,
) -> ([(&'static str, &'static str); 1], String) {
    (
        [(CONTENT_TYPE.as_str(), METRICS_CONTENT_TYPE)],
        metrics.render(),
    )
}

#[cfg(test)]
mod tests;
