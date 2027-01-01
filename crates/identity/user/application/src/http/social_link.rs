//! `POST /api/social-identities/{provider}/link`, and the frontend address that the callback of a
//! link flow redirects to.
//!
//! A redirect of the browser cannot carry a bearer header, so a signed-in user starts the flow with
//! this call, which returns the authorization URL and sets the flow-binding cookie. The optional
//! JSON body carries the `twoFactorCode` that the step-up check needs for an account with two-factor
//! authentication.

pub mod problem;
pub mod redirect;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::header::{CACHE_CONTROL, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ApiPath, ClientDetails, Problem, ValidationProblem};

use crate::command::social_link::StartSocialLink;
use crate::http::social_problem::SocialLinkProblem;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::caller::Caller;
use super::social_sign_in::{SocialSignInState, scheme_and_host};
use problem::of_link;

/// The route that starts a link; `S` is the application state that holds the
/// [`SocialSignInState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    SocialSignInState: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(social_link_start_post))
}

/// What the start of a link answers with.
#[derive(Debug, Serialize, ToSchema)]
pub struct AuthorizationUrl {
    /// The address of the consent screen of the provider.
    #[schema(
        format = "uri",
        example = "https://oauth.mock.example/github/authorize?state=abc123"
    )]
    pub authorization_url: String,
}

/// The `twoFactorCode` of the body, when the body is JSON and has one; any other body is read as an
/// empty one.
fn two_factor_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()?
        .get("twoFactorCode")?
        .as_str()
        .map(str::to_owned)
}

/// Starts the link of a provider for the signed-in user.
///
/// # Errors
///
/// 400 for a provider that is not supported, 401 without a token, for a token without a session
/// and for a wrong second-factor code, 403 without a recent sign-in or a second-factor code, 409
/// for a provider that is linked, 503 while the store of the state cannot answer.
#[utoipa::path(
    post,
    path = "/social-identities/{provider}/link",
    operation_id = "social_link_start_post",
    tag = "OAuth",
    summary = "Start linking a social provider",
    description = "Requires a signed-in user with a recent sign-in and, when two-factor is enabled, a valid `twoFactorCode` (a wrong code answers 401, `Invalid two-factor code.`). Call it with credentials included, so the browser keeps the flow-binding cookie. Records the user in the OAuth state, sets the flow-binding cookie and returns the provider authorization URL. The callback of this flow links the provider account to that user, issues no tokens and redirects to the frontend with a result code.",
    params(("provider" = String, Path, description = "Supported social OAuth provider.", pattern = r"^[^\u0000]+$", example = "github")),
    request_body(
        content = Option<serde_json::Value>,
        content_type = "application/json",
        description = "Second factor, required when two-factor authentication is enabled.",
    ),
    responses(
        (status = 200, description = "Authorization URL of the provider.", body = inline(AuthorizationUrl)),
        (status = 400, description = "RFC 7807 problem response.", body = SocialLinkProblem, content_type = "application/problem+json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "RFC 7807 problem response.", body = SocialLinkProblem, content_type = "application/problem+json"),
        (status = 409, description = "RFC 7807 problem response.", body = SocialLinkProblem, content_type = "application/problem+json"),
        (status = 422, description = "The provider holds the NUL character", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 423, description = "The second factor of the account is locked after too many wrong codes", body = SocialLinkProblem, content_type = "application/problem+json"),
        (status = 429, description = "RFC 7807 problem response.", body = SocialLinkProblem, content_type = "application/problem+json"),
        (status = 503, description = "Provider unavailable", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn social_link_start_post(
    State(state): State<SocialSignInState>,
    Caller(caller): Caller,
    ApiPath(provider): ApiPath<String>,
    (headers, client): (HeaderMap, ClientDetails),
    body: Bytes,
) -> Response {
    let request = StartSocialLink {
        redirect_uri: format!(
            "{}/api/auth/social/{provider}/callback",
            scheme_and_host(&headers)
        ),
        provider,
        two_factor_code: two_factor_code(&body),
        client_address: client.ip_address,
    };
    match state.handler.start_link(&caller, &request).await {
        Ok(started) => {
            let mut response = (
                StatusCode::OK,
                Json(AuthorizationUrl {
                    authorization_url: started.authorization_url,
                }),
            )
                .into_response();
            let headers = response.headers_mut();
            let cookie = state
                .flow_cookie
                .header(&started.flow_binding_token, state.clock.now());
            headers.extend(cookie.map(|cookie| (SET_COOKIE, cookie)));
            headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            headers.insert("pragma", HeaderValue::from_static("no-cache"));
            response
        }
        Err(error) => of_link(error),
    }
}

#[cfg(test)]
mod tests;
