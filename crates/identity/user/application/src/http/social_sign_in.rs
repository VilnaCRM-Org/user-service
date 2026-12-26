//! `GET /api/auth/social/{provider}` and `GET /api/auth/social/{provider}/callback`.
//!
//! The callback also ends the flow of a signed-in user that links a provider: it answers 302 to the
//! frontend with the result code and issues no token.

pub mod cookie;
pub mod problem;

use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRef, Query, State};
use axum::http::header::{CACHE_CONTROL, COOKIE, HOST, LOCATION, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ApiPath, ClientDetails, Problem};
use shared_domain::Clock;
use user_domain::session::ClientContext;
use user_domain::social::{FLOW_BINDING_COOKIE, SocialFlowError};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::sign_in::SignedIn;
use crate::command::social_sign_in::{
    SocialCallback, SocialDenial, SocialOutcome, SocialSignInHandler,
};
use crate::http::passkey_sign_in::SignInAnswer;
use crate::http::sign_in::SignInOutput;
use crate::http::sign_in::cookie::AuthCookie;
use crate::http::social_link::redirect::LinkRedirect;
use crate::http::social_problem::{SocialConflictProblem, SocialProblem, SocialRejectionProblem};
use cookie::FlowCookie;
use problem::{of_flow, of_social};

/// The error code that a provider sends when the user refuses the consent screen.
const ACCESS_DENIED: &str = "access_denied";

/// What the social sign-in routes need.
#[derive(Debug, Clone)]
pub struct SocialSignInState {
    /// Signs users in with a social account.
    pub handler: Arc<SocialSignInHandler>,
    /// The lifetime of the cookie of the access token.
    pub cookie: AuthCookie,
    /// The cookie that binds a flow to its browser.
    pub flow_cookie: FlowCookie,
    /// Tells when the cookies start.
    pub clock: Arc<dyn Clock>,
    /// The frontend page that a link flow ends on.
    pub link_redirect: LinkRedirect,
}

/// The routes of the social sign-in; `S` is the application state that holds the
/// [`SocialSignInState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    SocialSignInState: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(oauth_social_initiate_get))
        .routes(routes!(oauth_social_callback_get))
}

/// Starts the flow of a social provider.
///
/// # Errors
///
/// 400 for a provider that is not supported, 503 while the store of the state cannot answer.
#[utoipa::path(
    get,
    path = "/auth/social/{provider}",
    operation_id = "oauth_social_initiate_get",
    tag = "OAuth",
    summary = "Start social OAuth flow",
    description = "Creates an OAuth state record, sets the flow-binding cookie, and redirects the client to the selected provider.",
    params(("provider" = String, Path, description = "Supported social OAuth provider.", pattern = r"^[^\u0000]+$", example = "github")),
    responses(
        (status = 302, description = "Redirect to the external social provider."),
        (status = 400, description = "RFC 7807 problem response.", body = SocialProblem, content_type = "application/problem+json"),
        (status = 503, description = "Provider or state store unavailable", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = "default", description = "Problem response.", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn oauth_social_initiate_get(
    State(state): State<SocialSignInState>,
    ApiPath(provider): ApiPath<String>,
    headers: HeaderMap,
) -> Response {
    let redirect_uri = format!(
        "{}/api/auth/social/{provider}/callback",
        scheme_and_host(&headers)
    );
    match state.handler.start(&provider, &redirect_uri).await {
        Ok(started) => redirect(
            &state,
            &started.authorization_url,
            &started.flow_binding_token,
        ),
        Err(error) => of_flow(error).into_response(),
    }
}

/// The 302 answer of a started flow, with the binding cookie.
fn redirect(state: &SocialSignInState, location: &str, binding: &str) -> Response {
    let mut response = StatusCode::FOUND.into_response();
    let headers = response.headers_mut();
    headers.extend(
        HeaderValue::try_from(location)
            .ok()
            .map(|location| (LOCATION, location)),
    );
    headers.extend(
        state
            .flow_cookie
            .header(binding, state.clock.now())
            .map(|cookie| (SET_COOKIE, cookie)),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Completes the flow of a social provider.
///
/// # Errors
///
/// 400 for missing parameters and a state of another provider, 422 for a state that is invalid,
/// expired or replayed and for an address that the provider does not verify, 409 for an
/// unconfirmed or a duplicate account and for a provider account that was unlinked, 423 for a
/// locked account, 503 while the
/// provider or the store of the state is unavailable.
#[utoipa::path(
    get,
    path = "/auth/social/{provider}/callback",
    operation_id = "oauth_social_callback_get",
    tag = "OAuth",
    summary = "Handle social OAuth callback",
    description = "Consumes the OAuth state, exchanges the provider code, requires the flow-binding cookie from the initiate redirect, and returns either tokens or a pending 2FA session. A link flow started by a signed-in user redirects to the frontend with a result code instead and issues no tokens.",
    params(
        ("provider" = String, Path, description = "Supported social OAuth provider.", pattern = r"^[^\u0000]+$", example = "github"),
        ("code" = Option<String>, Query, description = "Authorization code received from the provider. Absent when the user refused the consent screen.", pattern = r"^[^\u0000]+$", example = "provider-code-123"),
        ("error" = Option<String>, Query, description = "Sent by the provider instead of `code` when the user refuses the consent screen (`access_denied`). Any other value is rejected as missing parameters.", pattern = r"^[^\u0000]+$", example = "access_denied"),
        ("state" = String, Query, description = "OAuth state value received from the provider.", pattern = r"^[^\u0000]+$", example = "state-123"),
        ("__Host-oauth_flow_binding" = String, Cookie, description = "The flow-binding cookie that the initiate redirect set; a callback without it is rejected as missing parameters.", example = "binding-123"),
    ),
    responses(
        (status = 200, description = "Direct sign-in or pending 2FA response.", body = inline(SignInAnswer), content_type = "application/json"),
        (status = 302, description = "Link flow result: redirect to the frontend, no tokens are issued."),
        (status = 400, description = "RFC 7807 problem response.", body = SocialProblem, content_type = "application/problem+json"),
        (status = 409, description = "RFC 7807 problem response.", body = SocialConflictProblem, content_type = "application/problem+json"),
        (status = 422, description = "RFC 7807 problem response.", body = SocialRejectionProblem, content_type = "application/problem+json"),
        (status = 423, description = "Account temporarily locked after failed sign-ins; `Retry-After` carries the wait.", body = SocialProblem, content_type = "application/problem+json"),
        (status = 503, description = "The provider, a store or the password hasher is unavailable; a new sign-in starts the flow again.", body = SocialProblem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn oauth_social_callback_get(
    State(state): State<SocialSignInState>,
    ApiPath(provider): ApiPath<String>,
    Query(query): Query<Vec<(String, String)>>,
    headers: HeaderMap,
    client: ClientDetails,
) -> Response {
    // The last value of a repeated parameter wins, as in PHP.
    let parameter = |name: &str| {
        query
            .iter()
            .rev()
            .find_map(|(key, value)| (key == name).then(|| value.clone()))
            .unwrap_or_default()
    };
    let (code, state_value, error) = (parameter("code"), parameter("state"), parameter("error"));
    let flow_binding = cookie_value(&headers, FLOW_BINDING_COOKIE);
    let denied = code.is_empty() && error == ACCESS_DENIED;
    if (code.is_empty() && !denied) || state_value.is_empty() || flow_binding.is_empty() {
        return of_flow(SocialFlowError::MissingParameters).into_response();
    }
    let result = if denied {
        let denial = SocialDenial {
            provider: provider.clone(),
            state: state_value,
            flow_binding,
        };
        state.handler.deny(&denial).await.map(SocialOutcome::Link)
    } else {
        let callback = SocialCallback {
            provider: provider.clone(),
            code,
            state: state_value,
            flow_binding,
            client: context(client),
        };
        state.handler.callback(&callback).await
    };
    match result {
        Ok(SocialOutcome::SignedIn(signed_in)) => succeeded(&state, &signed_in),
        Ok(SocialOutcome::Link(result)) => linked(&state, &provider, result),
        Err(error) => of_social(error),
    }
}

/// The 302 answer of a link flow: the frontend page with the result code. No token, no session
/// cookie.
fn linked(state: &SocialSignInState, provider: &str, result: &str) -> Response {
    let mut response = StatusCode::FOUND.into_response();
    let headers = response.headers_mut();
    let location = HeaderValue::try_from(state.link_redirect.url(provider, result)).ok();
    headers.extend(location.map(|location| (LOCATION, location)));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("pragma", HeaderValue::from_static("no-cache"));
    response
}

/// The client as the sign-in reads it; an address that is unknown is `0.0.0.0`.
fn context(client: ClientDetails) -> ClientContext {
    ClientContext {
        ip_address: if client.ip_address.is_empty() {
            "0.0.0.0".to_owned()
        } else {
            client.ip_address
        },
        user_agent: client.user_agent,
    }
}

/// The 200 answer of a sign-in, with the auth cookie when tokens were issued.
fn succeeded(state: &SocialSignInState, signed_in: &SignedIn) -> Response {
    let mut response = (StatusCode::OK, Json(SignInOutput::of(signed_in))).into_response();
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("pragma", HeaderValue::from_static("no-cache"));
    if let SignedIn::Tokens(tokens) = signed_in
        && let Some(cookie) = state
            .cookie
            .header(&tokens.access_token, false, state.clock.now())
    {
        headers.insert(SET_COOKIE, cookie);
    }
    response
}

/// The value of the cookie `name`, empty when the request has none.
fn cookie_value(headers: &HeaderMap, name: &str) -> String {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then(|| value.to_owned()))
        .unwrap_or_default()
}

/// `https://host` of the request, as Symfony's `getSchemeAndHttpHost` reads it.
pub(super) fn scheme_and_host(headers: &HeaderMap) -> String {
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .filter(|scheme| matches!(*scheme, "http" | "https"))
        .unwrap_or("http");
    let host = headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("localhost");
    format!("{scheme}://{host}")
}

#[cfg(test)]
mod tests;
