//! `PUT /api/users/{id}`.
//!
//! The same flow as the update, with the address, the initials and both passwords required.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::FromRef;
use axum::http::HeaderMap;
use axum::response::Response;
use serde::Deserialize;
use shared_application::http::{ApiPath, Problem, ValidationProblem};
use shared_domain::{CommandBus, QueryBus};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::caller::Caller;
use crate::http::get_user::document::{Format, OwnUserOutput};
use crate::http::two_factor::RetryAfterSeconds;
use crate::http::update_user::input::{Mode, Sent};
use crate::http::update_user::{UpdateBuses, apply, parse_body, read_target, validated};
use crate::problem::update_user::UpdateRejection;

/// The body of a replacement.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::UserPutDto)]
pub struct UserPutDto {
    /// The e-mail address of the account.
    #[serde(default)]
    #[schema(
        value_type = String,
        required = true,
        format = "email",
        max_length = 255,
        example = "update-user@example.com"
    )]
    pub email: Option<String>,
    /// The initials of the owner.
    #[serde(default)]
    #[schema(
        value_type = String,
        required = true,
        max_length = 255,
        pattern = r"^(?!\d)[^\u0000]*\S[^\u0000]*$",
        example = "Update User"
    )]
    pub initials: Option<String>,
    /// The current password.
    #[serde(default, rename = "oldPassword")]
    #[schema(
        value_type = String,
        required = true,
        max_length = 255,
        pattern = r"^[^\u0000]*\S[^\u0000]*$",
        example = "Password1!"
    )]
    pub old_password: Option<String>,
    /// The new password.
    #[serde(default, rename = "newPassword")]
    #[schema(
        value_type = String,
        required = true,
        max_length = 64,
        pattern = r"^(?=[^\u0000]*[0-9])(?=[^\u0000]*[A-Z])[^\u0000]{8,64}$",
        example = "Password1!"
    )]
    pub new_password: Option<String>,
    /// The second-factor code, for a change of the address of an account with two-factor
    /// authentication.
    #[serde(default, rename = "twoFactorCode")]
    #[schema(max_length = 32, pattern = r"^[^\u0000]*$", example = "123456")]
    pub two_factor_code: Option<String>,
}

impl UserPutDto {
    fn sent(self) -> Sent {
        Sent {
            email: self.email,
            initials: self.initials,
            old_password: self.old_password,
            new_password: self.new_password,
            two_factor_code: self.two_factor_code,
        }
    }
}

/// Replaces the record of the caller.
///
/// # Errors
///
/// 406 for a format other than JSON and JSON-LD, 404 when nobody has the identifier, 403 for the
/// record of another user, 415 for a body of another media type, 400 for a body that is not the
/// expected JSON or a wrong current password, 422 for input that breaks a rule, 401 or 403 when the
/// step-up of an address change fails.
#[utoipa::path(
    put,
    path = "/users/{id}",
    operation_id = "api_users_id_put",
    tag = "User",
    summary = "Replaces the User resource.",
    description = "Replaces the User resource.",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6c")
    ),
    request_body(content = UserPutDto, content_type = "application/json"),
    responses(
        (status = 200, description = "User updated", body = OwnUserOutput, content_type = "application/json"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User not found", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 423, description = "The account is locked after too many wrong current passwords or wrong second-factor codes; Retry-After tells how long", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "Too many requests: a short limit of the client (no `code`), or a daily limit of the mails of an address change, which `code` names: EMAIL_CHANGE_LIMIT_REACHED, SIGNUP_CLIENT_LIMIT_REACHED, SIGNUP_RECIPIENT_LIMIT_REACHED or SIGNUP_DAILY_LIMIT_REACHED", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 406, description = "Not acceptable", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The lockout or the limits of the address changes cannot be checked; Retry-After tells how long to wait", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn replace_user_http(
    buses: UpdateBuses,
    Caller(principal): Caller,
    ApiPath(id): ApiPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, UpdateRejection> {
    let format = Format::negotiate(&headers)?;
    let target = read_target(&buses.queries, &principal, &id).await?;
    let dto: UserPutDto = parse_body(&headers, &body).await?;
    let resolved = validated(&buses.queries, &target, Mode::Replace, dto.sent(), None).await?;
    let updated = apply(&buses, principal, &target, resolved).await?;
    Ok(format.item(&updated))
}

/// The route of the replacement; `S` is the application state that holds the buses.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(replace_user_http))
}

#[cfg(test)]
mod tests;
