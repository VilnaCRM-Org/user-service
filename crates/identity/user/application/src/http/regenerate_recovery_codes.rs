//! `POST /api/2fa/recovery-codes`.

pub mod body;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ClientDetails, Problem};

use super::caller::Caller;
use super::confirm_two_factor::RecoveryCodesOutput;
use super::setup_two_factor::body::assert_empty_body;
use super::two_factor::RetryAfterSeconds;
use super::two_factor::TwoFactorState;
use crate::problem::two_factor::of_two_factor;
use body::RegenerateRecoveryCodesBody;

/// Invalidates the recovery codes and generates eight new ones; it needs a sign-in of the last
/// five minutes.
///
/// # Errors
///
/// 400 for a body with content, 401 without a user, 403 when two-factor authentication is off or the sign-in is too old.
#[utoipa::path(
    post,
    path = "/2fa/recovery-codes",
    operation_id = "regenerate_recovery_codes_http",
    tag = "Authentication",
    summary = "Regenerate recovery codes",
    description = "Invalidates all existing recovery codes and generates 8 new ones. Requires recent authentication (sudo mode).",
    request_body(
        content(
            (RegenerateRecoveryCodesBody = "application/json"),
            (RegenerateRecoveryCodesBody = "application/graphql"),
            (RegenerateRecoveryCodesBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Recovery codes regenerated"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "2FA not enabled or re-authentication required"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn regenerate_recovery_codes_http(
    State(state): State<TwoFactorState>,
    Caller(principal): Caller,
    client: ClientDetails,
    request_body: Bytes,
) -> Response {
    if let Err(problem) = assert_empty_body(&request_body) {
        return problem.into_response();
    }
    match state
        .regenerate
        .regenerate(&principal, &client.ip_address)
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
