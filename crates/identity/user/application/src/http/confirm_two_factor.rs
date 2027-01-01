//! `POST /api/2fa/confirm`.

pub mod body;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ClientDetails, Problem, ValidatedJson};

use super::caller::Caller;
use super::two_factor::RetryAfterSeconds;
use super::two_factor::TwoFactorState;
use crate::problem::two_factor::of_two_factor;
use body::ConfirmTwoFactorBody;

/// The recovery codes of a confirmed setup.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct RecoveryCodesOutput {
    /// The codes in the clear; they are shown once.
    pub recovery_codes: Vec<String>,
}

impl std::fmt::Debug for RecoveryCodesOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryCodesOutput")
            .finish_non_exhaustive()
    }
}

/// Validates the TOTP code, enables two-factor authentication, generates the recovery codes and
/// revokes the other sessions.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not JSON, 401 for a wrong code or a setup that was never started, 409
/// when two-factor authentication is on already, 422 for a body that breaks its rules.
#[utoipa::path(
    post,
    path = "/2fa/confirm",
    operation_id = "confirm_2fa_http",
    tag = "Authentication",
    summary = "Confirm two-factor authentication setup",
    description = "Validates TOTP code, enables 2FA, generates recovery codes, and revokes other sessions.",
    request_body(
        content(
            (ConfirmTwoFactorBody = "application/json"),
            (ConfirmTwoFactorBody = "application/graphql"),
            (ConfirmTwoFactorBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "2FA confirmed, recovery codes returned"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid code or authentication required"),
        (status = 403, description = "The token does not hold the user role", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Two-factor authentication is already enabled"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn confirm_two_factor_http(
    State(state): State<TwoFactorState>,
    Caller(principal): Caller,
    client: ClientDetails,
    ValidatedJson(body): ValidatedJson<ConfirmTwoFactorBody>,
) -> Response {
    match state
        .confirm
        .confirm(&principal, &body.two_factor_code, &client.ip_address)
        .await
    {
        Ok(recovery_codes) => {
            (StatusCode::OK, Json(RecoveryCodesOutput { recovery_codes })).into_response()
        }
        Err(error) => of_two_factor(&error).into_response(),
    }
}

#[cfg(test)]
mod tests;
