//! The request counters and the request duration histogram of the metric catalogue (FR-18).

use std::sync::Arc;

use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::{Counter, Histogram, Label, Metrics};
use tokio::time::Instant;

pub mod sampler;

/// Prefix of the routes that are counted: the API, without the health checks.
const API_PREFIX: &str = "/api";
const HEALTH_PREFIX: &str = "/api/health";

/// Counts every request to an API route (not the health checks) and its response.
///
/// The invocation is counted by route template and method, the response by route template, method
/// and status class, and the seconds to the response go into the duration histogram with the same
/// three labels.
///
/// The route template is the label, never the concrete path, so a client cannot add series. A
/// request that matched no route is not counted.
pub async fn count_requests(
    State(metrics): State<Arc<dyn Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let route = counted_route(&request);
    let operation = operation_label(request.method());
    if let Some(route) = &route {
        metrics.increment(
            Counter::EndpointInvocations,
            &[(Label::Endpoint, route), (Label::Operation, operation)],
        );
    }
    let started = Instant::now();
    let response = next.run(request).await;
    if let Some(route) = &route {
        let labels = [
            (Label::Endpoint, route.as_str()),
            (Label::Operation, operation),
            (Label::Status, status_class(response.status())),
        ];
        metrics.increment(Counter::EndpointOperations, &labels);
        metrics.observe(
            Histogram::HttpRequestDuration,
            &labels,
            started.elapsed().as_secs_f64(),
        );
    }
    response
}

fn counted_route(request: &Request) -> Option<String> {
    let route = request.extensions().get::<MatchedPath>()?.as_str();
    (route.starts_with(API_PREFIX) && !route.starts_with(HEALTH_PREFIX)).then(|| route.to_owned())
}

/// The method as a label, from a fixed set: a client can send any token as a method, and each one
/// would add series until the budget is gone.
const fn operation_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "get",
        Method::HEAD => "head",
        Method::POST => "post",
        Method::PUT => "put",
        Method::PATCH => "patch",
        Method::DELETE => "delete",
        Method::OPTIONS => "options",
        _ => "other",
    }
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
