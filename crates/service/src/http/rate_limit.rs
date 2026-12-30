//! The in-app rate limiters in the middleware stack: every request below `/api/` takes its tokens
//! before the router sees it, and a request without a token is answered with the `429` of the PHP
//! service.
//!
//! The body of a request is read only where a limiter needs it (the e-mail of a sign-in, the
//! client of a token request, a `GraphQL` document) and handed on unread otherwise.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;
use shared_application::rate_limit::catalogue::{LIMITERS, SIGNUP_MAIL_IP};
use shared_application::rate_limit::{
    BearerIdentity, Callers, MissingLimit, PendingSessions, RateLimitGate, RateLimiter,
    RequestFacts, Verdict,
};
use shared_domain::port::rate_limit::{BucketSpec, TokenBucketStore};
use shared_domain::{Clock, Counter, Label, Metrics};
use tracing::warn;
use user_domain::access_token::AccessTokenVerifier;

use crate::config::limits::RateLimitsSettings;
use crate::http::auth;
use crate::http::client_address::ClientAddress;

/// The paths whose body decides a limiter.
const BODY_PATHS: [&str; 5] = [
    "/api/graphql",
    "/api/signin",
    "/api/signin/2fa",
    "/api/passkeys/signin/options",
    "/api/oauth/token",
];
/// The health check, which is served even when the store of the buckets is down.
const HEALTH_PATH: &str = "/api/health";
/// The limiter that `refresh_token` borrows its limit from, as in PHP.
const REFRESH_TOKEN_LIMIT_FROM: &str = "oauth_token";

/// The state of the middleware: the gate and the largest body it reads.
#[derive(Debug, Clone)]
pub struct RateLimitState {
    /// Decides whether a request may pass.
    pub gate: Arc<RateLimitGate>,
    /// The largest body that is read to find a key; a larger one is a `413`.
    pub max_body: usize,
    /// Counts the requests that were refused and the answers the store of the buckets failed to
    /// give.
    pub metrics: Arc<dyn Metrics>,
}

/// Who the access token of a request belongs to, decided by the verifier of every request, so
/// that the limiters of an authenticated subject and `global_api_authenticated` see the caller
/// that the authentication sees.
#[derive(Debug)]
struct VerifiedSubject(Arc<dyn AccessTokenVerifier>);

impl BearerIdentity for VerifiedSubject {
    fn subject(&self, token: &str) -> Option<String> {
        self.0
            .verify(token)
            .ok()
            .map(|principal| principal.subject().to_owned())
    }
}

/// The gate over `store`, with the limits of `settings`; a caller is known by `verifier`.
///
/// `pending` finds the user of a pending two-factor session.
///
/// # Errors
///
/// [`MissingLimit`] when `settings` has no limit for a limiter of the catalogue.
pub fn gate(
    store: Arc<dyn TokenBucketStore>,
    clock: Arc<dyn Clock>,
    settings: &RateLimitsSettings,
    verifier: Arc<dyn AccessTokenVerifier>,
    pending: Arc<dyn PendingSessions>,
) -> Result<RateLimitGate, MissingLimit> {
    Ok(RateLimitGate::new(
        RateLimiter::new(store, clock, limits(settings))?,
        Callers::new(Arc::new(VerifiedSubject(verifier))),
        pending,
    ))
}

/// The bucket of each limiter of the catalogue that `settings` configures.
pub(crate) fn limits(settings: &RateLimitsSettings) -> HashMap<&'static str, BucketSpec> {
    LIMITERS
        .iter()
        .filter_map(|limiter| {
            let from = if limiter.name == "refresh_token" {
                REFRESH_TOKEN_LIMIT_FROM
            } else {
                limiter.name
            };
            let limit = settings.get(from)?;
            Some((
                limiter.name,
                BucketSpec {
                    max_requests: limit.max_requests,
                    interval: limit.interval,
                },
            ))
        })
        .collect()
}

/// Takes the tokens of the request, and answers `429` or `503` when it may not pass.
pub async fn limit_rate(
    State(state): State<RateLimitState>,
    request: Request,
    next: Next,
) -> Response {
    let (parts, body) = request.into_parts();
    let (bytes, body) = match read_body(&parts, body, state.max_body).await {
        Ok(read) => read,
        Err(problem) => return problem.into_response(),
    };
    let text = String::from_utf8_lossy(&bytes);
    let address = client_address(&parts);
    let token = auth::cookie(&parts.headers).unwrap_or_default();
    let verdict = state
        .gate
        .check(&facts(&parts, &text, &address, &token))
        .await;
    match verdict {
        Verdict::Allowed => next.run(Request::from_parts(parts, body)).await,
        Verdict::Limited {
            limiter,
            retry_after,
        } => {
            state
                .metrics
                .increment(Counter::RateLimitRejections, &[(Label::Limiter, limiter)]);
            limited(&parts, limiter, retry_after)
        }
        Verdict::Unavailable { retry_after } => {
            state
                .metrics
                .increment(Counter::RateLimitStoreFailures, &[]);
            // The health check reports the dependencies, the cache of the buckets among them: it
            // must answer when that cache is down.
            if parts.uri.path() == HEALTH_PATH {
                next.run(Request::from_parts(parts, body)).await
            } else {
                unavailable(retry_after)
            }
        }
    }
}

/// The body as bytes and as a body to hand on, when a limiter needs it; the body untouched and no
/// bytes otherwise.
async fn read_body(
    parts: &Parts,
    body: Body,
    max_body: usize,
) -> Result<(axum::body::Bytes, Body), Problem> {
    if parts.method != Method::POST || !BODY_PATHS.contains(&parts.uri.path()) {
        return Ok((axum::body::Bytes::new(), body));
    }
    let bytes = to_bytes(body, max_body)
        .await
        .map_err(|_error| Problem::too_large())?;
    Ok((bytes.clone(), Body::from(bytes)))
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> &str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// The address of the client as text, `0.0.0.0` when it is not known.
fn client_address(parts: &Parts) -> String {
    parts
        .extensions
        .get::<ClientAddress>()
        .map_or_else(|| "0.0.0.0".to_owned(), |client| client.0.to_string())
}

fn facts<'a>(
    parts: &'a Parts,
    body: &'a str,
    address: &'a str,
    auth_cookie: &'a str,
) -> RequestFacts<'a> {
    RequestFacts {
        method: parts.method.as_str(),
        path: parts.uri.path(),
        query: parts.uri.query().unwrap_or_default(),
        content_type: header_text(&parts.headers, header::CONTENT_TYPE),
        authorization: header_text(&parts.headers, header::AUTHORIZATION),
        auth_cookie,
        body,
        client_ip: address,
    }
}

/// Whole seconds, rounded up and at least one, as the `Retry-After` header names them.
fn retry_seconds(wait: Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
        .max(1)
}

fn with_retry_after(mut response: Response, wait: Duration) -> Response {
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(retry_seconds(wait)));
    response
}

/// The code of the `429` of a client that used up its sign-up mails.
const SIGNUP_CLIENT_LIMIT: &str = "SIGNUP_CLIENT_LIMIT_REACHED";

/// The `event` of the log line of a request that was limited.
const EVENT: &str = "api.rate_limit.exceeded";

fn limited(parts: &Parts, limiter: &str, wait: Duration) -> Response {
    let (endpoint, method) = (parts.uri.path(), parts.method.as_str());
    #[rustfmt::skip]
    warn!(event = EVENT, endpoint, method, limiter, "Rate limit exceeded");
    with_retry_after(refusal(limiter).into_response(), wait)
}

/// The `429` of a limiter; the one of the sign-up mails has a code, because a client shows it in its
/// own words.
fn refusal(limiter: &str) -> Problem {
    let problem = Problem::titled(StatusCode::TOO_MANY_REQUESTS, "Too Many Requests")
        .with_detail("Rate limit exceeded. Please try again later.");
    if limiter == SIGNUP_MAIL_IP {
        problem.with_public_code(SIGNUP_CLIENT_LIMIT)
    } else {
        problem
    }
}

fn unavailable(wait: Duration) -> Response {
    let problem = Problem::new(StatusCode::SERVICE_UNAVAILABLE)
        .with_detail("The service is temporarily unavailable. Please try again later.");
    with_retry_after(problem.into_response(), wait)
}

#[cfg(test)]
mod tests;
