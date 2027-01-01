//! `POST /api/2fa/disable`.

pub mod body;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ClientDetails, Problem, ValidatedJson};

use super::caller::Caller;
use super::two_factor::RetryAfterSeconds;
use super::two_factor::TwoFactorState;
use crate::problem::two_factor::of_two_factor;
use body::DisableTwoFactorBody;

/// Verifies the TOTP or recovery code, disables two-factor authentication, clears the secret and
/// deletes the recovery codes.
///
/// # Errors
///
/// 415 for a body of another media type, 401 for a wrong code, 403 when two-factor authentication is
/// off, 422 for a body that breaks its rules, 423 while the second factor of the account is locked.
#[utoipa::path(
    post,
    path = "/2fa/disable",
    operation_id = "disable_2fa_http",
    tag = "Authentication",
    summary = "Disable two-factor authentication",
    description = "Verifies TOTP or recovery code, disables 2FA, clears secret, and deletes all recovery codes.",
    request_body(
        content(
            (DisableTwoFactorBody = "application/json"),
            (DisableTwoFactorBody = "application/graphql"),
            (DisableTwoFactorBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 204, description = "2FA disabled successfully"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid code or authentication required"),
        (status = 403, description = "2FA is not enabled"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 423, description = "The second factor of the account is locked after too many wrong codes", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn disable_two_factor_http(
    State(state): State<TwoFactorState>,
    Caller(principal): Caller,
    client: ClientDetails,
    ValidatedJson(body): ValidatedJson<DisableTwoFactorBody>,
) -> Response {
    match state
        .disable
        .disable(&principal, &body.two_factor_code, &client.ip_address)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => of_two_factor(&error).into_response(),
    }
}

#[cfg(test)]
mod tests;
