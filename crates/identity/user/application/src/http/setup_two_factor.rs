//! `POST /api/2fa/setup`.

pub mod body;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ClientDetails, Problem};
use user_domain::two_factor::TotpSetup;

use super::caller::Caller;
use super::two_factor::TwoFactorState;
use crate::problem::two_factor::of_two_factor;
use body::{SetupTwoFactorBody, assert_empty_body};

/// The secret and the provisioning URI of a setup.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct SetupTwoFactorOutput {
    /// The `otpauth://` URI of the authenticator.
    pub otpauth_uri: String,
    /// The secret in Base32.
    pub secret: String,
}

impl std::fmt::Debug for SetupTwoFactorOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupTwoFactorOutput")
            .finish_non_exhaustive()
    }
}

impl SetupTwoFactorOutput {
    /// The answer of a setup.
    #[must_use]
    pub fn of(setup: TotpSetup) -> Self {
        Self {
            otpauth_uri: setup.otpauth_uri,
            secret: setup.secret,
        }
    }
}

/// Generates a TOTP secret and a provisioning URI for the authenticated user.
///
/// # Errors
///
/// 400 for a body other than none or `{}`, 401 without a user, 403 for a token without the user
/// role and for a sign-in that is not recent, 409 when two-factor authentication is on already.
#[utoipa::path(
    post,
    path = "/2fa/setup",
    operation_id = "setup_2fa_http",
    tag = "Authentication",
    summary = "Set up two-factor authentication",
    description = "Generates a TOTP secret and provisioning URI for the authenticated user. Requires a confirmed account (an unconfirmed one answers 403, `account_unconfirmed`) and a recent sign-in (an older session answers 403, `Re-authentication required.`).",
    request_body(
        content(
            (SetupTwoFactorBody = "application/json"),
            (SetupTwoFactorBody = "application/graphql"),
            (SetupTwoFactorBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "2FA setup payload generated"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "The token does not hold the user role, the account is not confirmed (`account_unconfirmed`) or the sign-in is not recent", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Two-factor authentication is already enabled"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn setup_two_factor_http(
    State(state): State<TwoFactorState>,
    Caller(principal): Caller,
    client: ClientDetails,
    request_body: Bytes,
) -> Response {
    if let Err(problem) = assert_empty_body(&request_body) {
        return problem.into_response();
    }
    match state.setup.setup(&principal, &client.ip_address).await {
        Ok(setup) => (StatusCode::OK, Json(SetupTwoFactorOutput::of(setup))).into_response(),
        Err(error) => of_two_factor(&error).into_response(),
    }
}

#[cfg(test)]
mod tests;
