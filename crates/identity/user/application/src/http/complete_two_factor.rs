//! `POST /api/signin/2fa`.

pub mod body;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ClientDetails, Problem, ValidatedJson};
use shared_domain::Clock;
use user_domain::session::ClientContext;

use super::two_factor::RetryAfterSeconds;
use crate::command::complete_two_factor::{
    CompleteTwoFactorHandler, CompleteTwoFactorRequest, Completed,
};
use crate::http::sign_in::cookie::AuthCookie;
use crate::problem::complete_two_factor::of_complete;
use body::CompleteTwoFactorBody;

/// What the completion of a sign-in needs.
#[derive(Debug, Clone)]
pub struct CompleteTwoFactorState {
    /// Completes sign-ins.
    pub handler: Arc<CompleteTwoFactorHandler>,
    /// The lifetime of the cookie of the access token.
    pub cookie: AuthCookie,
    /// Tells when the cookie starts.
    pub clock: Arc<dyn Clock>,
}

/// How the completion ended, as the client reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompleteTwoFactorOutput {
    /// Always `true`: the account has two-factor authentication.
    #[serde(rename = "2fa_enabled")]
    pub two_factor_enabled: bool,
    /// The access token.
    pub access_token: String,
    /// The refresh token.
    pub refresh_token: String,
    /// How many recovery codes are left; present with the warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_codes_remaining: Option<u64>,
    /// The warning that few recovery codes are left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

impl CompleteTwoFactorOutput {
    /// The answer of a sign-in that ended as `completed`.
    #[must_use]
    pub fn of(completed: &Completed) -> Self {
        Self {
            two_factor_enabled: true,
            access_token: completed.tokens.access_token.clone(),
            refresh_token: completed.tokens.refresh_token.clone(),
            recovery_codes_remaining: completed.recovery_codes_remaining,
            warning: completed.warning.clone(),
        }
    }
}

impl CompleteTwoFactorRequest {
    /// The request of a body that passed its rules, from `client`.
    #[must_use]
    pub fn of_body(body: CompleteTwoFactorBody, client: ClientDetails) -> Self {
        Self {
            pending_session_id: body.pending_session_id,
            two_factor_code: body.two_factor_code,
            client: ClientContext {
                ip_address: client.ip_address,
                user_agent: client.user_agent,
            },
        }
    }
}

/// Completes a sign-in with the code of the second factor.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not JSON, 422 for a body that breaks
/// its rules, 401 for a pending session that is invalid or expired and for a wrong code, 423 while the second
/// factor of the account is locked.
#[utoipa::path(
    post,
    path = "/signin/2fa",
    operation_id = "signin_2fa_http",
    tag = "Authentication",
    summary = "Complete two-factor sign in",
    description = "Validates pending 2FA session and TOTP code, then issues access and refresh tokens.",
    request_body(
        content(
            (CompleteTwoFactorBody = "application/json"),
            (CompleteTwoFactorBody = "application/graphql"),
            (CompleteTwoFactorBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "2FA completed successfully"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid or expired 2FA session/code"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 423, description = "The second factor of the account is locked after too many wrong codes", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn signin_2fa_http(
    State(state): State<CompleteTwoFactorState>,
    client: ClientDetails,
    ValidatedJson(body): ValidatedJson<CompleteTwoFactorBody>,
) -> Response {
    let request = CompleteTwoFactorRequest::of_body(body, client);
    match state.handler.complete(&request).await {
        Ok(completed) => succeeded(&state, &completed),
        Err(error) => of_complete(&error).into_response(),
    }
}

/// The 200 answer of a completed sign-in, with the auth cookie.
fn succeeded(state: &CompleteTwoFactorState, completed: &Completed) -> Response {
    let mut response =
        (StatusCode::OK, Json(CompleteTwoFactorOutput::of(completed))).into_response();
    if let Some(cookie) = state.cookie.header(
        &completed.tokens.access_token,
        completed.remember_me,
        state.clock.now(),
    ) {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}

#[cfg(test)]
mod tests;
