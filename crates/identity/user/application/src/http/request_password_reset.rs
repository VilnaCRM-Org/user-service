//! `POST /api/reset-password`.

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

use crate::command::request_password_reset::RequestPasswordReset;
use crate::problem::request_password_reset::of_request_password_reset;
use input::{MAX_REST, check};

/// The body of a request for a password reset.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = EmptyResponse::RequestPasswordResetDto)]
pub struct RequestPasswordResetBody {
    /// The e-mail address of the account.
    #[serde(default)]
    #[schema(
        required = true,
        format = "email",
        max_length = 254,
        example = "password-reset@example.com"
    )]
    pub email: String,
}

/// Requests a password reset over the command bus.
///
/// The answer does not depend on whether the address belongs to an account. The mail is in the
/// language `locale`.
///
/// # Errors
///
/// The 422 problem with every violation of the input, the 429 problem of an address that asked
/// too often, the 500 problem when the request cannot be handled.
pub async fn request(
    commands: &Arc<dyn CommandBus>,
    email: &str,
    max: usize,
    locale: Locale,
) -> Result<(), Problem> {
    check(email, max).map_err(Problem::validation_failed)?;
    commands
        .dispatch(RequestPasswordReset::new(email).with_locale(locale))
        .await
        .map_err(of_request_password_reset)
}

/// Requests a password reset: a token is mailed to the owner of the address, if there is one.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON, 422 for an
/// address that is blank, invalid or longer than 254 characters, 429 for an address that asked more
/// than three times in an hour.
#[utoipa::path(
    post,
    path = "/reset-password",
    operation_id = "request_password_reset",
    tag = "User reset password",
    summary = "Request a password reset",
    description = "Initiates a password reset process by sending a reset token to the provided email address.",
    request_body(
        content(
            (RequestPasswordResetBody = "application/json"),
            (RequestPasswordResetBody = "application/ld+json"),
        ),
    ),
    responses(
        (status = 204, description = "Password reset request accepted"),
        (status = 400, description = "Invalid request payload"),
        (status = 404, description = "User not found"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Password reset rate limit exceeded"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn request_password_reset(
    RequestLocale(locale): RequestLocale,
    State(commands): State<Arc<dyn CommandBus>>,
    ApiJson(body): ApiJson<RequestPasswordResetBody>,
) -> Result<StatusCode, Problem> {
    request(&commands, &body.email, MAX_REST, locale).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The route of the request; `S` is the application state that holds the command bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(request_password_reset))
}

#[cfg(test)]
mod tests;
