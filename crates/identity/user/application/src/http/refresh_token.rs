//! `POST /api/token`.

pub mod body;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ClientDetails, Problem, ValidatedJson};

use crate::command::refresh_token::{RefreshTokenHandler, RefreshTokenRequest};
use crate::command::sign_in::session::IssuedTokens;
use crate::problem::refresh_token::of_refresh;
use body::RefreshTokenBody;

/// What the refresh handler needs.
#[derive(Debug, Clone)]
pub struct RefreshTokenState {
    /// Exchanges refresh tokens.
    pub handler: Arc<RefreshTokenHandler>,
}

/// The new tokens, as the client reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefreshTokenOutput {
    /// The new access token.
    pub access_token: String,
    /// The new refresh token.
    pub refresh_token: String,
}

impl RefreshTokenOutput {
    /// The answer of a refresh that issued `tokens`.
    #[must_use]
    pub fn of(tokens: IssuedTokens) -> Self {
        Self {
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
        }
    }
}

/// Exchanges a refresh token for a new access and refresh token (token rotation).
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not JSON, 422 for a blank token, 401
/// for a token that is invalid, expired, revoked or replayed.
#[utoipa::path(
    post,
    path = "/token",
    operation_id = "refresh_token_http",
    tag = "Authentication",
    summary = "Refresh access token",
    description = "Exchanges a valid refresh token for new access and refresh tokens (token rotation).",
    request_body(
        content(
            (RefreshTokenBody = "application/json"),
            (RefreshTokenBody = "application/graphql"),
            (RefreshTokenBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Tokens refreshed successfully"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid, expired, or revoked refresh token"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn refresh_token_http(
    State(state): State<RefreshTokenState>,
    client: ClientDetails,
    ValidatedJson(body): ValidatedJson<RefreshTokenBody>,
) -> Response {
    let request = RefreshTokenRequest {
        refresh_token: body.refresh_token,
        client_address: client.ip_address,
    };
    match state.handler.refresh(&request).await {
        Ok(tokens) => (StatusCode::OK, Json(RefreshTokenOutput::of(tokens))).into_response(),
        Err(error) => of_refresh(error).into_response(),
    }
}

#[cfg(test)]
mod tests;
