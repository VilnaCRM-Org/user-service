//! The handler of `GET /api/oauth/authorize`.
//!
//! The caller is the signed-in user: the access-control layer of the service has verified the
//! token and left its principal in the request, and [`ResourceOwners`] turns it into the resource
//! owner. The answer is a redirect, or an RFC 6749 error as the token endpoint writes it.
#![expect(
    unused_qualifications,
    reason = "the utoipa path macro qualifies the type of the `params` entry itself"
)]

use std::fmt::Debug;

use axum::extract::{Request, State};
use axum::http::header::{
    AUTHORIZATION, CACHE_CONTROL, LOCATION, REFERRER_POLICY, WWW_AUTHENTICATE,
};
use axum::http::{Extensions, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;
use utoipa::{IntoParams, ToSchema};

use super::{OAuthState, failure};
use crate::authorize_endpoint::owner::{OwnerError, ResourceOwner};
use crate::token_endpoint::{TokenError, TokenRequest};

/// Resolves the signed-in user of a request.
#[async_trait::async_trait]
pub trait ResourceOwners: Debug + Send + Sync {
    /// The user that the authentication layer left in `extensions`.
    ///
    /// # Errors
    ///
    /// Returns [`OwnerError::Unauthenticated`] for a caller that is not (or no longer) a signed-in
    /// user, and [`OwnerError::Unavailable`] when the stores of the user fail.
    async fn resolve(&self, extensions: &Extensions) -> Result<ResourceOwner, OwnerError>;
}

/// The query of an authorization request, as the contract documents it.
#[derive(Debug, IntoParams)]
#[into_params(parameter_in = Query)]
#[expect(
    dead_code,
    reason = "the type only describes the query parameters of the contract; the handler reads the raw query"
)]
struct AuthorizeParams {
    /// Response type
    #[param(min_length = 1, pattern = r"^code$", example = "code")]
    response_type: String,
    /// Client ID
    #[param(min_length = 1, example = "dc0bc6323f16fecd4224a3860ca894c5")]
    client_id: String,
    /// Redirect uri
    #[param(min_length = 1, example = "https://example.com")]
    redirect_uri: String,
    /// Scope
    #[param(min_length = 1, example = "profile email")]
    scope: Option<String>,
    /// State
    #[param(min_length = 1, example = "af0ifjsldkj")]
    state: Option<String>,
}

/// The body of an RFC 6749 error, as the contract documents it.
#[derive(Debug, ToSchema)]
#[expect(
    dead_code,
    reason = "the type only describes the error body of the contract"
)]
struct AuthorizeError {
    /// The error code.
    error: String,
    /// What is wrong.
    error_description: String,
    /// What to check, when the service has something to add; the key is omitted, never null.
    #[schema(nullable = false)]
    hint: Option<String>,
}

/// The address of the `Location` header of a redirect.
#[derive(Debug, utoipa::ToSchema)]
#[schema(value_type = String, format = "uri")]
#[expect(dead_code, reason = "the type only documents the schema of the header")]
pub struct LocationUri(String);

/// Redirects the signed-in user back to the client with an authorization code.
///
/// The request is the one of RFC 6749 section 4.1.1 with the PKCE parameters of RFC 7636
/// (`code_challenge` and `code_challenge_method`).
#[utoipa::path(
    get,
    path = "/oauth/authorize",
    operation_id = "oauth_authorize_get",
    tag = "OAuth",
    summary = "Start OAuth authorization flow",
    description = "Redirects the resource owner to grant access and returns an authorization code.",
    params(AuthorizeParams),
    responses(
        (
            status = 200,
            description = "Redirect target served HTML response.",
            content_type = "text/html"
        ),
        (
            status = 302,
            description = "Redirect to the provided redirect URI with authorization code.",
            headers(("Location" = inline(LocationUri), description = "The URI to redirect to for user authorization"))
        ),
        (
            status = 400,
            description = "Unsupported grant type",
            body = inline(AuthorizeError),
            content_type = "application/json"
        ),
        (
            status = 401,
            description = "Invalid client credentials, or authentication required",
            content(
                (inline(AuthorizeError) = "application/json"),
                (Problem = "application/problem+json"),
            )
        ),
        (
            status = 500,
            description = "Internal server error",
            body = Problem,
            content_type = "application/problem+json"
        ),
    ),
)]
pub async fn authorize(State(state): State<OAuthState>, request: Request) -> Response {
    let (Some(endpoint), Some(owners)) = (state.authorize_endpoint, state.resource_owners) else {
        return Problem::new(StatusCode::SERVICE_UNAVAILABLE).into_response();
    };
    let (parts, _body) = request.into_parts();
    let owner = match owners.resolve(&parts.extensions).await {
        Ok(owner) => owner,
        Err(OwnerError::Unauthenticated(detail)) => return unauthenticated(detail),
        Err(error @ OwnerError::Unavailable) => return Problem::internal(&error).into_response(),
    };
    let query = TokenRequest::parse(None, parts.uri.query().unwrap_or_default().as_bytes(), None);
    match endpoint.authorize(&query, &owner).await {
        Ok(location) => redirect(&location),
        Err(TokenError::OAuth(error)) => failure(&error, parts.headers.get(AUTHORIZATION)),
        Err(error @ (TokenError::Unavailable | TokenError::Signing(_))) => {
            Problem::internal(&error).into_response()
        }
    }
}

/// The 302 to `location`. The location carries a code or an error: no cache keeps it and no
/// request that follows names the page it came from.
pub(super) fn redirect(location: &str) -> Response {
    HeaderValue::from_str(location).map_or_else(
        |_invalid| Problem::new(StatusCode::INTERNAL_SERVER_ERROR).into_response(),
        |location| {
            (
                StatusCode::FOUND,
                [
                    (LOCATION, location),
                    (CACHE_CONTROL, HeaderValue::from_static("no-store")),
                    (REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
                ],
            )
                .into_response()
        },
    )
}

/// The 401 document of a caller that is not signed in.
fn unauthenticated(detail: &'static str) -> Response {
    let mut answer = Problem::blank(StatusCode::UNAUTHORIZED)
        .with_detail(detail)
        .into_response();
    answer
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    answer
}

#[cfg(test)]
mod tests;
