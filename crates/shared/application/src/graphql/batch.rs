//! GraphQL batch requests are refused (OWASP API2:2023).

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};

use crate::http::Problem;
use crate::http::limits::BodyLimits;

const GRAPHQL_PATH: &str = "/api/graphql";
const BATCH_DETAIL: &str =
    "GraphQL batch requests are not allowed. Use individual requests (OWASP API2:2023).";

/// Answers the 400 `about:blank` problem when the body posted to `/api/graphql` is a JSON list.
pub async fn reject_batch(
    State(limits): State<BodyLimits>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST || request.uri().path() != GRAPHQL_PATH {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(body, limits.max_body).await else {
        return Problem::too_large().into_response();
    };
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'[') {
        return Problem::blank(StatusCode::BAD_REQUEST)
            .with_detail(BATCH_DETAIL)
            .into_response();
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

#[cfg(test)]
mod tests;
