//! `POST /api/users/{id}/resend-confirmation-email`.

use std::sync::Arc;
use std::time::SystemTime;

use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use serde_json::Value;
use shared_application::http::{ApiPath, Problem};
use shared_application::i18n::RequestLocale;
use shared_domain::{Arg, BusError, CommandBus, Locale};
use time::OffsetDateTime;
use user_domain::access_token::Principal;
use user_domain::confirmation::ResendTooSoon;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::resend_confirmation::{ResendConfirmation, ResendConfirmationError};
use crate::http::caller::Caller;
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::{access_denied, signup_mail_limit};

/// The detail of the 400 problem of a body that is not JSON.
const INVALID_JSON: &str = "Invalid JSON body.";

/// The detail of the 400 problem of a JSON list.
const EXPECTED_OBJECT: &str = "Request body must be a JSON object.";

/// The body of a resend: it has no fields.
#[derive(Debug, ToSchema)]
#[schema(as = User::RetryDto)]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "a unit struct would be documented as a null schema, and the contract has an empty object"
)]
pub struct RetryDto {}

/// A moment as PHP writes `DateTimeInterface::ATOM` in UTC: `2024-01-24T12:43:01+00:00`.
#[must_use]
pub fn atom(moment: SystemTime) -> String {
    let moment = OffsetDateTime::from(moment);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00",
        moment.year(),
        u8::from(moment.month()),
        moment.day(),
        moment.hour(),
        moment.minute(),
        moment.second()
    )
}

/// The problem of a body that PHP refuses: nothing is expected, so an empty body, an object, `null` (the
/// contract allows it) and an empty list are fine.
///
/// # Errors
///
/// The 400 problem of a body that is not JSON or is a list with entries.
pub fn check_body(body: &[u8]) -> Result<(), Problem> {
    if body.is_empty() {
        return Ok(());
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(_) | Value::Null) => Ok(()),
        Ok(Value::Array(entries)) if entries.is_empty() => Ok(()),
        Ok(Value::Array(_)) => {
            Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(EXPECTED_OBJECT))
        }
        Ok(_) | Err(_) => Err(Problem::new(StatusCode::BAD_REQUEST).with_detail(INVALID_JSON)),
    }
}

/// The 429 problem of a resend that came too early.
#[must_use]
pub fn too_soon(refusal: &ResendTooSoon) -> Problem {
    Problem::translated(
        StatusCode::TOO_MANY_REQUESTS,
        ResendTooSoon::TRANSLATION_TEMPLATE,
        vec![("datetime", Arg::from(atom(refusal.retry_at)))],
    )
    .with_code(ResendTooSoon::CODE)
}

/// The 404 problem of a user that does not exist.
#[must_use]
pub fn user_not_found() -> Problem {
    Problem::translated(
        StatusCode::NOT_FOUND,
        ResendConfirmationError::USER_NOT_FOUND_TEMPLATE,
        Vec::new(),
    )
    .with_code(ResendConfirmationError::USER_NOT_FOUND_CODE)
}

/// The problem of a failed resend: 404, 403, 429 with the moment in the text, 429 when
/// the sign-up mails of the day are used up, or the 500
/// problem, whose cause is logged once.
#[must_use]
pub fn of_resend(error: BusError<ResendConfirmationError>) -> Problem {
    match error {
        BusError::Handler(ResendConfirmationError::UserNotFound) => user_not_found(),
        BusError::Handler(ResendConfirmationError::Forbidden) => access_denied(),
        BusError::Handler(ResendConfirmationError::TooSoon(refusal)) => too_soon(&refusal),
        BusError::Handler(ResendConfirmationError::MailLimit(reached)) => {
            signup_mail_limit(reached)
        }
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(ResendConfirmationError::Store(_))) => Problem::internal(&failure),
    }
}

/// Sends a new confirmation mail to the user `id` over the bus, in the language `locale`.
///
/// # Errors
///
/// See [`of_resend`].
pub async fn resend(
    commands: &Arc<dyn CommandBus>,
    caller: Option<Principal>,
    id: &str,
    locale: Locale,
) -> Result<(), Problem> {
    commands
        .dispatch(ResendConfirmation {
            id: id.to_owned(),
            caller,
            locale,
        })
        .await
        .map_err(of_resend)
}

/// Resends the confirmation mail.
///
/// # Errors
///
/// 401 without a sign-in, 400 for a body that is not an object, 404 for an unknown user, 403 for
/// another user's account, 429 before the wait of the last mail has passed.
#[utoipa::path(
    post,
    path = "/users/{id}/resend-confirmation-email",
    operation_id = "api_users_idresend-confirmation-email_post",
    tag = "User",
    summary = "Resends confirmation email",
    description = "Resends confirmation email",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6b")
    ),
    request_body(content = Option<RetryDto>, content_type = "application/json", description = "This operation does not expect a body."),
    responses(
        (status = 200, description = "Email was send again"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User not found", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "Too many requests: a short limit of the client (no `code`), or a daily limit of the confirmation mails, which `code` names", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn resend_confirmation_http(
    State(commands): State<Arc<dyn CommandBus>>,
    Caller(principal): Caller,
    RequestLocale(locale): RequestLocale,
    ApiPath(id): ApiPath<String>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    check_body(&body)?;
    resend(&commands, Some(principal), &id, locale).await?;
    Ok(StatusCode::OK)
}

/// The route of the resend; `S` is the application state that holds the command bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(resend_confirmation_http))
}

#[cfg(test)]
mod tests;
