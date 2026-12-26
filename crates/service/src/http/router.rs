//! The assembled router: routes, fallbacks and the fixed middleware order (AD-15, AD-14).

use std::sync::Arc;

use axum::Router;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{get, post};
use shared_application::http::fallback::{method_not_allowed, not_found};
use shared_application::http::guards::reject_invalid_user_id;

use crate::config::{AppEnv, Config};
use crate::graphql::handler::{execute, explorer};
use crate::graphql::schema::ApiSchema;
use crate::http::auth::authenticate;
use crate::http::docs::{docs_asset, docs_page, openapi_json};
use crate::http::ping::ping;
use crate::http::session_gate::require_active_session;
use crate::http::version::version;
use crate::http::{AppState, pipeline};
use crate::openapi::api_router;

/// Builds the complete router.
///
/// It holds the REST routes, the `GraphQL` route (with the explorer in `dev` only), liveness, the
/// documentation routes and the two fallbacks, all under one middleware stack whose first layer is
/// the outermost.
pub fn assemble(state: &AppState, schema: ApiSchema, config: &Config) -> Router {
    let (rest, _document) = api_router().split_for_parts();
    let mut graphql = post(execute);
    if config.app_env == AppEnv::Dev {
        graphql = graphql.get(explorer);
    }
    let routes = rest
        .route_layer(from_fn(reject_invalid_user_id))
        .with_state(state.clone());
    let routes = routes
        .route("/api/graphql", graphql.with_state(schema))
        .route("/ping", get(ping))
        .route("/healthz", get(ping))
        .route(
            "/version.json",
            get(version).with_state(Arc::from(config.app.commit_sha.as_str())),
        )
        .route("/api/docs", get(docs_page))
        .route("/api/docs/openapi.json", get(openapi_json))
        .route("/api/docs/{*file}", get(docs_asset))
        .fallback(not_found)
        .layer(from_fn_with_state(
            state.session_gate.clone(),
            require_active_session,
        ))
        .layer(from_fn_with_state(
            Arc::clone(&state.verifier),
            authenticate,
        ));
    // Symfony's router listener matches the route, and answers 405 for a method the path does not
    // support, before the firewall runs. The 405 is therefore set after the authentication layers:
    // a route's default 405 is wrapped by them, the handler set here replaces it unwrapped. An
    // unknown path keeps the authentication in front of its 404.
    let routes = routes.method_not_allowed_fallback(method_not_allowed);
    pipeline::apply(routes, state, config)
}

#[cfg(test)]
mod tests;
