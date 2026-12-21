//! The HTTP adapter of the OAuth server: the state, the router and the handler of
//! `POST /api/oauth/token`.
//!
//! The endpoint answers in the format of League's `OAuthServerException` and `BearerTokenResponse`,
//! not as a problem document: an RFC 6749 error is `{error, error_description, hint}`.
//! Only a failure of the server itself is the generic 500 problem.

pub mod authorize;

use std::fmt::Write as _;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, PRAGMA, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::Problem;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::authorize_endpoint::AuthorizeEndpoint;
use crate::authorize_endpoint::redirect::error_location;
use crate::token_endpoint::{OAuthError, TokenEndpoint, TokenError, TokenRequest, TokenResponse};
use authorize::ResourceOwners;

/// The `Content-Type` of a token response, as League sets it.
const TOKEN_CONTENT_TYPE: &str = "application/json; charset=UTF-8";

/// The state of the OAuth routes.
#[derive(Debug, Clone, Default)]
pub struct OAuthState {
    /// The token endpoint; `None` while the service has no database, which answers 503.
    pub token_endpoint: Option<Arc<TokenEndpoint>>,
    /// The authorization endpoint; `None` while the service has no database, which answers 503.
    pub authorize_endpoint: Option<Arc<AuthorizeEndpoint>>,
    /// Resolves the signed-in user of an authorization request.
    pub resource_owners: Option<Arc<dyn ResourceOwners>>,
}

/// The routes of the OAuth server; `S` is the application state that holds an [`OAuthState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    OAuthState: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(authorize::authorize))
        .routes(routes!(token))
}

/// The body of a request, as the contract documents it.
#[derive(Debug, Serialize, ToSchema)]
struct TokenRequestDoc {
    /// The grant to use.
    #[schema(
        pattern = "^(authorization_code|refresh_token|client_credentials)$",
        example = "client_credentials"
    )]
    grant_type: String,
    /// The client; may come from the `Basic` header instead.
    #[schema(pattern = r"^[^\u0000]+$", nullable = false)]
    client_id: Option<String>,
    /// The secret of the client; may come from the `Basic` header instead.
    #[schema(pattern = r"^[^\u0000]+$", nullable = false)]
    client_secret: Option<String>,
    /// The redirect URI of the authorization request.
    #[schema(
        format = "uri",
        pattern = r"^https?://[^\u0000]+$",
        nullable = false,
        example = "https://example.com"
    )]
    redirect_uri: Option<String>,
    /// The authorization code.
    #[schema(pattern = r"^[^\u0000]+$", nullable = false)]
    code: Option<String>,
    /// The refresh token.
    #[schema(pattern = r"^[^\u0000]+$", nullable = false)]
    refresh_token: Option<String>,
    /// The scopes, separated by spaces.
    #[schema(pattern = r"^[^\u0000]+$", nullable = false, example = "profile email")]
    scope: Option<String>,
}

/// The body of a token answer.
#[derive(Debug, Serialize, ToSchema)]
struct TokenBody {
    /// Always `Bearer`.
    token_type: &'static str,
    /// Seconds until the access token expires.
    expires_in: u64,
    /// The signed access token.
    access_token: String,
    /// The refresh token, for the grants that issue one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    refresh_token: Option<String>,
}

impl From<TokenResponse> for TokenBody {
    fn from(response: TokenResponse) -> Self {
        Self {
            token_type: "Bearer",
            expires_in: response.expires_in,
            access_token: response.access_token,
            refresh_token: response.refresh_token,
        }
    }
}

/// The body of an RFC 6749 error.
#[derive(Debug, Serialize, ToSchema)]
struct ErrorBody {
    /// The error code.
    error: &'static str,
    /// What is wrong.
    error_description: &'static str,
    /// What to check.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    hint: Option<String>,
}

/// The body of the RFC 6749 error of a request that the endpoint cannot serve, as the contract
/// documents it: it always carries the hint.
#[derive(Debug, Serialize, ToSchema)]
struct RequestErrorBody {
    /// The error code.
    error: &'static str,
    /// What is wrong.
    error_description: &'static str,
    /// What to check.
    hint: String,
}

impl From<&OAuthError> for ErrorBody {
    fn from(error: &OAuthError) -> Self {
        Self {
            error: error.error(),
            error_description: error.message(),
            hint: error.hint().map(str::to_owned),
        }
    }
}

/// Exchanges authorization data for an access token.
///
/// The body is a form or a JSON object; the client may authenticate with the `Basic` header.
#[utoipa::path(
    post,
    path = "/oauth/token",
    operation_id = "oauth_token_post",
    tag = "OAuth",
    summary = "Exchange authorization data for tokens",
    description = "Exchanges an authorization code, client credentials, or a refresh token for an OAuth access token; the authorization code and refresh token grants also return a refresh token.",
    request_body(
        content = inline(TokenRequestDoc),
        content_type = "application/json",
    ),
    responses(
        (
            status = 200,
            description = "OAuth access token response",
            body = inline(TokenBody),
            content_type = "application/json"
        ),
        (
            status = 400,
            description = "Unsupported grant type",
            body = inline(RequestErrorBody),
            content_type = "application/json"
        ),
        (
            status = 401,
            description = "Invalid client credentials",
            body = inline(ErrorBody),
            content_type = "application/json"
        ),
        (
            status = 500,
            description = "Internal server error",
            body = Problem,
            content_type = "application/problem+json"
        ),
    ),
    security(()),
)]
pub async fn token(State(state): State<OAuthState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(endpoint) = state.token_endpoint else {
        return Problem::new(StatusCode::SERVICE_UNAVAILABLE).into_response();
    };
    let authorization = headers.get(AUTHORIZATION);
    let request = TokenRequest::parse(
        header_text(&headers, CONTENT_TYPE.as_str()),
        &body,
        authorization.and_then(|value| value.to_str().ok()),
    );
    match endpoint.respond(&request).await {
        Ok(response) => success(response),
        Err(TokenError::OAuth(error)) => failure(&error, authorization),
        Err(error @ (TokenError::Unavailable | TokenError::Signing(_))) => {
            Problem::internal(&error).into_response()
        }
    }
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn success(response: TokenResponse) -> Response {
    let mut answer = Json(TokenBody::from(response)).into_response();
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(TOKEN_CONTENT_TYPE));
    headers.insert(PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    answer
}

/// The body as PHP's `json_encode` writes it: `/` and every non-ASCII character escaped.
fn php_json(body: &ErrorBody) -> String {
    let text = serde_json::to_string(body).unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '/' => out.push_str("\\/"),
            ascii if ascii.is_ascii() => out.push(ascii),
            other => {
                let mut units = [0_u16; 2];
                for unit in other.encode_utf16(&mut units) {
                    let _written = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out
}

/// The error answer: the redirect that carries an authorization error to the client, or the JSON
/// of the error; a 401 to a request with an `Authorization` header names the scheme the client has
/// to use, as League does.
fn failure(error: &OAuthError, authorization: Option<&HeaderValue>) -> Response {
    if let Some(base) = error.redirect() {
        return authorize::redirect(&error_location(
            base,
            &[
                ("error", Some(error.error())),
                ("error_description", Some(error.message())),
                ("hint", error.hint()),
            ],
        ));
    }
    let status = StatusCode::from_u16(error.status()).unwrap_or(StatusCode::BAD_REQUEST);
    let mut answer = (
        status,
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/json")),
            (PRAGMA, HeaderValue::from_static("no-cache")),
            (CACHE_CONTROL, HeaderValue::from_static("no-store, private")),
        ],
        php_json(&ErrorBody::from(error)),
    )
        .into_response();
    if status == StatusCode::UNAUTHORIZED
        && let Some(header) = authorization.filter(|header| !header.is_empty())
    {
        let challenge = if header.as_bytes().starts_with(b"Bearer") {
            HeaderValue::from_static("Bearer realm=\"OAuth\"")
        } else {
            HeaderValue::from_static("Basic realm=\"OAuth\"")
        };
        answer.headers_mut().insert(WWW_AUTHENTICATE, challenge);
    }
    answer
}

#[cfg(test)]
mod tests;
