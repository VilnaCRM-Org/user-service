//! `POST /api/reset-password/confirm`.

pub mod input;

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use serde::Deserialize;
use shared_application::http::{ApiJson, Problem};
use shared_application::i18n::RequestLocale;
use shared_domain::{CommandBus, Locale};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::confirm_password_reset::ConfirmPasswordReset;
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::confirm_password_reset::of_confirm_password_reset;
use input::check;

/// The body of a confirmation of a password reset.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = EmptyResponse::ConfirmPasswordResetDto)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmPasswordResetBody {
    /// The token of the reset mail.
    #[serde(default)]
    #[schema(
        required = true,
        max_length = 255,
        pattern = r"^[^\u0000]*$",
        example = "reset-confirm-token"
    )]
    pub token: String,
    /// The new password of the account.
    #[serde(default)]
    #[schema(
        required = true,
        min_length = 8,
        max_length = 64,
        pattern = r"^[^\u0000]*[A-Z][^\u0000]*$",
        example = "passWORD1"
    )]
    pub new_password: String,
}

/// Confirms a password reset over the command bus.
///
/// The notice to the owner is in the language `locale`.
///
/// # Errors
///
/// The 422 problem with every violation of the input, the 404 problem of an unknown token or a
/// missing account, the 400 problem of an expired or used token, the 500 problem when the
/// confirmation cannot be stored.
pub async fn confirm(
    commands: &Arc<dyn CommandBus>,
    token: &str,
    new_password: &str,
    locale: Locale,
) -> Result<(), Problem> {
    check(token, new_password).map_err(Problem::validation_failed)?;
    commands
        .dispatch(ConfirmPasswordReset {
            locale,
            token: token.to_owned(),
            new_password: new_password.to_owned(),
        })
        .await
        .map_err(of_confirm_password_reset)
}

/// Confirms a password reset: the token of the mail sets a new password, and every session of the
/// account ends.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON and for an
/// expired or used token, 404 for an unknown token, 422 for a token or password that breaks a rule.
#[utoipa::path(
    post,
    path = "/reset-password/confirm",
    operation_id = "confirm_password_reset",
    tag = "User reset password",
    summary = "Confirm a password reset",
    description = "Completes the password reset process by validating the reset token and setting a new password.",
    request_body(
        content(
            (ConfirmPasswordResetBody = "application/json"),
            (ConfirmPasswordResetBody = "application/ld+json"),
        ),
    ),
    responses(
        (status = 204, description = "Password reset confirmed"),
        (status = 400, description = "Invalid or expired password reset token"),
        (status = 404, description = "Password reset token not found"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn confirm_password_reset(
    RequestLocale(locale): RequestLocale,
    State(commands): State<Arc<dyn CommandBus>>,
    ApiJson(body): ApiJson<ConfirmPasswordResetBody>,
) -> Result<StatusCode, Problem> {
    confirm(&commands, &body.token, &body.new_password, locale).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The route of the confirmation; `S` is the application state that holds the command bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(confirm_password_reset))
}

#[cfg(test)]
mod tests;
