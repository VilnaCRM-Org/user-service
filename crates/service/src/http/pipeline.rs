//! The middleware stack of every request, in the order of the architecture (§6).
//!
//! From the outside in: request id, security headers, trace, metrics, panic guard, time budget,
//! client address, CORS, language negotiation, problem translation, body limit, `GraphQL` batch
//! guard, rate limiters, query rules, and
//! then the router, whose routes check the `id` of `/api/users/{id}` before their handler.

use std::sync::Arc;

use axum::Router;
use axum::http::HeaderName;
use axum::middleware::{from_fn, from_fn_with_state};
use shared_application::graphql::batch::reject_batch;
use shared_application::http::fallback::panic_response;
use shared_application::http::limits::{BodyLimits, limit_body};
use shared_application::http::middleware::request_timeout;
use shared_application::http::query_rules::validate_query;
use shared_application::http::render::render_problems;
use shared_application::i18n::negotiate_locale;
use shared_application::metrics::count_requests;
use tower::ServiceBuilder;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;
use user_infrastructure::crypto::ClientGate;

use crate::config::{AppEnv, Config};
use crate::http::AppState;
use crate::http::client_address::{ClientAddressPolicy, resolve_client_address};
use crate::http::cors::{Cors, cross_origin};
use crate::http::headers::secure_response;
use crate::http::passkey_gate::{PasskeyGate, Readiness, gate_passkeys};
use crate::http::password_cap::limit_password_checks;
use crate::http::rate_limit::limit_rate;
use crate::http::request_id::{REQUEST_ID_HEADER, sanitize_request_id};
use crate::http::trace;

/// Which peers may name the client address, and in which header.
fn gateway_policy(state: &AppState, config: &Config) -> ClientAddressPolicy {
    ClientAddressPolicy::new(
        config
            .gateway
            .client_ip_header
            .parse::<HeaderName>()
            .unwrap_or_else(|_invalid| HeaderName::from_static("x-forwarded-for")),
        config.gateway.trusted_cidrs.clone(),
        Arc::clone(&state.metrics),
    )
}

/// The gate of the passkeys as the configuration sets it.
fn passkey_gate(config: &Config) -> PasskeyGate {
    PasskeyGate {
        production: config.app_env == AppEnv::Prod,
        readiness: Readiness {
            traffic_enabled: config.passkey.production_traffic_enabled,
            monitoring_ready: config.passkey.production_monitoring_ready,
        },
        max_body: config.max_body_bytes,
    }
}

/// Wraps `router` in the whole stack.
pub fn apply(router: Router, state: &AppState, config: &Config) -> Router {
    let limits = BodyLimits {
        max_body: config.max_body_bytes,
        avatar_max: usize::try_from(config.avatars.max_bytes).unwrap_or(usize::MAX),
    };
    let gateway = gateway_policy(state, config);
    let middleware = ServiceBuilder::new()
        .layer(from_fn(sanitize_request_id))
        .layer(SetRequestIdLayer::new(REQUEST_ID_HEADER, MakeRequestUuid))
        .layer(PropagateRequestIdLayer::new(REQUEST_ID_HEADER))
        .layer(from_fn(secure_response))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(trace::make_span)
                .on_response(trace::on_response)
                .on_failure(()),
        )
        .layer(from_fn_with_state(
            Arc::clone(&state.metrics),
            count_requests,
        ))
        .layer(CatchPanicLayer::custom(panic_response))
        .layer(from_fn_with_state(config.request_timeout, request_timeout))
        .layer(from_fn_with_state(
            Arc::new(gateway),
            resolve_client_address,
        ))
        .layer(from_fn_with_state(
            Arc::new(ClientGate::new(config.auth.password_hash_max_per_client)),
            limit_password_checks,
        ))
        .layer(from_fn_with_state(
            Arc::new(Cors::new(&config.app.cors_allow_origin)),
            cross_origin,
        ))
        .layer(from_fn(negotiate_locale))
        .layer(from_fn_with_state(
            Arc::clone(&state.translator),
            render_problems,
        ))
        .layer(from_fn_with_state(limits, limit_body))
        .layer(from_fn_with_state(limits, reject_batch))
        .option_layer(
            state
                .rate_limit
                .clone()
                .map(|limiter| from_fn_with_state(limiter, limit_rate)),
        )
        .layer(from_fn_with_state(passkey_gate(config), gate_passkeys))
        .layer(from_fn(validate_query));
    router.layer(middleware)
}
