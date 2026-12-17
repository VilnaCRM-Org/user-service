//! The production gate of the passkeys.
//!
//! In `APP_ENV=prod` a passkey REST path or `GraphQL` mutation is answered `503`
//! `/errors/passkey-production-readiness` until the operator has switched passkey traffic on
//! (`PASSKEY_PRODUCTION_TRAFFIC_ENABLED`) and confirmed that the monitoring is in place
//! (`PASSKEY_PRODUCTION_MONITORING_READY`).
//!
//! It runs after the rate limiters and before the router, as the PHP
//! `PasskeyProductionReadinessListener` ran after the limiters, and it answers with the same
//! document and the same two details. Outside production nothing is checked.

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use shared_application::http::Problem;
use shared_application::rate_limit::RequestFacts;
use shared_application::rate_limit::graphql::mutations;

/// The `type` of the problem document.
pub const PROBLEM_TYPE: &str = "/errors/passkey-production-readiness";
/// The detail while passkey traffic is switched off.
pub const TRAFFIC_DISABLED: &str =
    "Passkey production traffic is disabled until production monitoring and alerts are ready.";
/// The detail while the monitoring is not confirmed.
pub const MONITORING_NOT_READY: &str = "Passkey production traffic requires latency, traffic, \
    error-rate, active-challenge, expired-challenge, and TTL-index monitoring before enablement.";

const GRAPHQL_PATH: &str = "/api/graphql";
/// The root mutation fields of the passkey ceremonies.
const GRAPHQL_FIELDS: [&str; 6] = [
    "passkeySignUpOptionsUser",
    "passkeySignUpCompleteUser",
    "passkeySignInOptionsUser",
    "passkeySignInCompleteUser",
    "passkeyRegistrationOptionsUser",
    "passkeyRegistrationCompleteUser",
];

/// The two switches the operator sets before passkey traffic is let into production.
#[derive(Debug, Clone, Copy)]
pub struct Readiness {
    /// `PASSKEY_PRODUCTION_TRAFFIC_ENABLED`.
    pub traffic_enabled: bool,
    /// `PASSKEY_PRODUCTION_MONITORING_READY`.
    pub monitoring_ready: bool,
}

/// The settings of the gate and the largest body it reads to find a `GraphQL` mutation.
#[derive(Debug, Clone, Copy)]
pub struct PasskeyGate {
    /// Whether `APP_ENV` is `prod`; the gate lets everything pass otherwise.
    pub production: bool,
    /// The switches of the operator.
    pub readiness: Readiness,
    /// The largest body that is read; the body limit has refused a larger one already.
    pub max_body: usize,
}

impl PasskeyGate {
    /// Why passkey traffic is refused, or `None` when it may pass.
    #[must_use]
    pub const fn refusal(&self) -> Option<&'static str> {
        if !self.readiness.traffic_enabled {
            Some(TRAFFIC_DISABLED)
        } else if !self.readiness.monitoring_ready {
            Some(MONITORING_NOT_READY)
        } else {
            None
        }
    }
}

/// Whether `path` is a passkey ceremony of the REST interface:
/// `^/api/passkeys/(signup|register|signin)/(options|complete)$`.
fn is_passkey_path(path: &str) -> bool {
    path.strip_prefix("/api/passkeys/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(kind, step)| {
            matches!(kind, "signup" | "register" | "signin")
                && matches!(step, "options" | "complete")
        })
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> &str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// Whether the request, with `body` as its body, runs a passkey mutation.
fn is_passkey_mutation(parts: &Parts, body: &str) -> bool {
    let facts = RequestFacts {
        method: parts.method.as_str(),
        path: parts.uri.path(),
        query: parts.uri.query().unwrap_or_default(),
        content_type: header_text(&parts.headers, header::CONTENT_TYPE),
        authorization: "",
        auth_cookie: "",
        body,
        client_ip: "",
    };
    mutations(&facts)
        .iter()
        .any(|invocation| GRAPHQL_FIELDS.contains(&invocation.field.as_str()))
}

fn unavailable(detail: &'static str) -> Response {
    let problem = Problem {
        r#type: PROBLEM_TYPE,
        title: "Service Unavailable",
        ..Problem::new(StatusCode::SERVICE_UNAVAILABLE)
    }
    .with_detail(detail);
    problem.plain_response()
}

/// Refuses passkey traffic in production until the gate is open.
pub async fn gate_passkeys(
    State(gate): State<PasskeyGate>,
    request: Request,
    next: Next,
) -> Response {
    let Some(detail) = gate.refusal().filter(|_detail| gate.production) else {
        return next.run(request).await;
    };
    let (parts, body) = request.into_parts();
    let (passkey, body) = if parts.method == Method::POST && is_passkey_path(parts.uri.path()) {
        (true, body)
    } else if parts.uri.path() == GRAPHQL_PATH {
        match to_bytes(body, gate.max_body).await {
            Ok(bytes) => {
                let found = is_passkey_mutation(&parts, &String::from_utf8_lossy(&bytes));
                (found, Body::from(bytes))
            }
            Err(_error) => return Problem::too_large().plain_response(),
        }
    } else {
        (false, body)
    };
    if passkey {
        return unavailable(detail);
    }
    next.run(Request::from_parts(parts, body)).await
}

#[cfg(test)]
mod tests;
