//! The request counters of the metric catalogue (FR-18).

use std::sync::Arc;

use axum::extract::{MatchedPath, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::{Counter, Label, Metrics};

/// Prefix of the routes that are counted: the API, without the health checks.
const API_PREFIX: &str = "/api";
const HEALTH_PREFIX: &str = "/api/health";

/// Counts every request to an API route (not the health checks) by route template and method,
/// and its response by route template and status class.
///
/// The route template is the label, never the concrete path, so a client cannot add series. A
/// request that matched no route is not counted.
pub async fn count_requests(
    State(metrics): State<Arc<dyn Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let route = counted_route(&request);
    if let Some(route) = &route {
        let operation = request.method().as_str().to_ascii_lowercase();
        metrics.increment(
            Counter::EndpointInvocations,
            &[(Label::Endpoint, route), (Label::Operation, &operation)],
        );
    }
    let response = next.run(request).await;
    if let Some(route) = &route {
        metrics.increment(
            Counter::EndpointOperations,
            &[
                (Label::Endpoint, route),
                (Label::Status, status_class(response.status())),
            ],
        );
    }
    response
}

fn counted_route(request: &Request) -> Option<String> {
    let route = request.extensions().get::<MatchedPath>()?.as_str();
    (route.starts_with(API_PREFIX) && !route.starts_with(HEALTH_PREFIX)).then(|| route.to_owned())
}

const fn status_class(status: StatusCode) -> &'static str {
    match status.as_u16() {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

#[cfg(test)]
mod tests;
