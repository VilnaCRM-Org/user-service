//! Cross-origin requests (PHP `nelmio_cors`): one regular expression of allowed origins.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_MAX_AGE,
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, CONTENT_TYPE, ORIGIN, VARY,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use regex::Regex;

const METHODS: &str = "GET, POST, PUT, PATCH, DELETE";
const HEADERS: &str = "Content-Type, Authorization, X-Request-Id, X-Correlation-Id";
const EXPOSED: &str = "Link";
const MAX_AGE: &str = "3600";
/// The default of `CORS_ALLOW_ORIGIN`, a pattern the `regex` crate cannot compile: it matches nothing.
const MATCHES_NOTHING: &str = "(?!)";

/// The origins that may call the API from a browser.
#[derive(Debug, Clone)]
pub struct Cors {
    origins: Option<Regex>,
}

impl Cors {
    /// The allow-list for `pattern`, matched case-insensitively against the whole origin (the
    /// pattern is wrapped as `^(?:pattern)$`, so an unanchored one cannot match a longer origin); a
    /// pattern that matches nothing, or that does not compile, allows no origin.
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        if pattern == MATCHES_NOTHING {
            return Self { origins: None };
        }
        let origins = Regex::new(&format!("(?i)^(?:{pattern})$"))
            .inspect_err(|error| tracing::error!(%error, "CORS_ALLOW_ORIGIN is not a valid pattern; no origin is allowed"))
            .ok();
        Self { origins }
    }

    fn allows(&self, origin: &HeaderValue) -> bool {
        origin
            .to_str()
            .ok()
            .zip(self.origins.as_ref())
            .is_some_and(|(origin, pattern)| pattern.is_match(origin))
    }
}

fn allowed_origin(cors: &Cors, headers: &HeaderMap) -> Option<HeaderValue> {
    headers
        .get(ORIGIN)
        .filter(|origin| cors.allows(origin))
        .cloned()
}

fn mark(response: &mut Response, origin: HeaderValue) {
    let headers = response.headers_mut();
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    headers.insert(
        ACCESS_CONTROL_ALLOW_CREDENTIALS,
        HeaderValue::from_static("true"),
    );
    headers.append(VARY, HeaderValue::from_static("Origin"));
}

/// The first header that a preflight asks to send and that the API does not allow.
fn unlisted_header(headers: &HeaderMap) -> Option<String> {
    let allowed: Vec<String> = HEADERS
        .split(',')
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    headers
        .get(ACCESS_CONTROL_REQUEST_HEADERS)?
        .to_str()
        .ok()?
        .split(',')
        .map(|name| name.trim().to_ascii_lowercase())
        .find(|name| !name.is_empty() && !allowed.contains(name))
}

/// The answer of a preflight that asks for a header the API does not allow.
fn unauthorized_header(header: &str) -> Response {
    let mut response = Response::new(axum::body::Body::from(format!(
        "Unauthorized header {header}"
    )));
    *response.status_mut() = StatusCode::BAD_REQUEST;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=UTF-8"),
    );
    response
}

/// Answers a preflight request itself and adds the CORS headers to the response of an allowed
/// origin; an origin that is not allowed gets none.
pub async fn cross_origin(State(cors): State<Arc<Cors>>, request: Request, next: Next) -> Response {
    let origin = allowed_origin(&cors, request.headers());
    let preflight = request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(ACCESS_CONTROL_REQUEST_METHOD);
    if preflight {
        let mut response = Response::new(axum::body::Body::empty());
        if let Some(origin) = origin {
            if let Some(header) = unlisted_header(request.headers()) {
                return unauthorized_header(&header);
            }
            mark(&mut response, origin);
            let headers = response.headers_mut();
            headers.insert(
                ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static(METHODS),
            );
            headers.insert(
                ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static(HEADERS),
            );
            headers.insert(ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static(MAX_AGE));
        }
        return response;
    }
    let mut response = next.run(request).await;
    if let Some(origin) = origin {
        mark(&mut response, origin);
        response.headers_mut().insert(
            ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static(EXPOSED),
        );
    }
    response
}

#[cfg(test)]
mod tests;
