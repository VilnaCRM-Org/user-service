//! `POST /api/users`.

pub mod input;

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Deserialize;
use shared_application::http::{ApiJson, Problem, ValidationProblem};
use shared_application::i18n::RequestLocale;
use shared_domain::{CommandBus, Locale, QueryBus, UuidGenerator};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::create_user::CreateUser;
use crate::http::get_user::document::{Format, UserOutput};
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::{of_create, of_read};
use crate::query::email_taken::EmailTaken;
use crate::query::get_user::UserView;
use input::{RawRegistration, check};

/// The body of a registration.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::UserRegisterDto)]
pub struct UserRegisterDto {
    /// The e-mail address of the account.
    #[serde(default)]
    #[schema(
        required = true,
        format = "email",
        max_length = 255,
        example = "create-user@example.com"
    )]
    pub email: String,
    /// The initials of the owner.
    #[serde(default)]
    #[schema(
        required = true,
        max_length = 255,
        pattern = r"^(?!\d)[^\u0000]*\S[^\u0000]*$",
        example = "Create User"
    )]
    pub initials: String,
    /// The password of the account.
    #[serde(default)]
    #[schema(
        required = true,
        min_length = 8,
        max_length = 64,
        pattern = r"^(?=[^\u0000]*[0-9])(?=[^\u0000]*[A-Z])[^\u0000]{8,64}$",
        example = "CreatePass1!"
    )]
    pub password: String,
    /// The version of the privacy text that the visitor accepted. Optional: without it no consent
    /// is recorded. A version that the service does not know is refused with the violation code
    /// `PRIVACY_VERSION_UNKNOWN`; the service sets the time of the consent itself.
    #[serde(default, rename = "acceptedPrivacyVersion")]
    #[schema(required = false, max_length = 64, example = "v2026-12")]
    pub accepted_privacy_version: Option<String>,
}

/// Registers a user over the buses and returns the account as the client reads it; the confirmation
/// mail is in the language `locale`.
///
/// # Errors
///
/// The 422 problem with every violation of the input, among them an address that is taken; the 409
/// problem of an address that another registration took in between; the 429 problem when the sign-up
/// mails of the day are used up; the 500 problem when the
/// registration cannot be stored.
pub async fn register(
    queries: &Arc<dyn QueryBus>,
    commands: &Arc<dyn CommandBus>,
    ids: &Arc<dyn UuidGenerator>,
    raw: &RawRegistration,
    locale: Locale,
) -> Result<UserView, Problem> {
    let taken = queries
        .ask(EmailTaken {
            email: raw.email.clone(),
        })
        .await
        .map_err(of_read)?;
    let valid = check(raw, taken).map_err(Problem::validation_failed)?;
    let command = CreateUser::new(ids.generate(), &valid.email, valid.initials, valid.password)
        .with_accepted_privacy_version(raw.accepted_privacy_version.clone())
        .with_locale(locale);
    let view = command.view();
    commands.dispatch(command).await.map_err(of_create)?;
    Ok(view)
}

/// Registers a user.
///
/// # Errors
///
/// 415 for a body of another media type, 406 for a format other than JSON and JSON-LD, 400 for a
/// body that is not the expected JSON, 422 for input that breaks a rule, 409 for an address that was
/// taken meanwhile, 429 when the sign-up mails of the client or of the day are used up.
#[utoipa::path(
    post,
    path = "/users",
    operation_id = "create_http",
    tag = "User",
    summary = "Creates a User resource.",
    description = "Creates a User resource.",
    request_body(content = UserRegisterDto, content_type = "application/json"),
    responses(
        (status = 201, description = "User created", body = UserOutput, content_type = "application/json"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 413, description = "Request body too large", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 406, description = "Not acceptable", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Conflict", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "Too many requests: a short limit of the client (no `code`), or a daily limit, which `code` names: SIGNUP_CLIENT_LIMIT_REACHED, SIGNUP_RECIPIENT_LIMIT_REACHED or SIGNUP_DAILY_LIMIT_REACHED", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn create_user(
    State(queries): State<Arc<dyn QueryBus>>,
    State(commands): State<Arc<dyn CommandBus>>,
    State(ids): State<Arc<dyn UuidGenerator>>,
    (locale, headers): (RequestLocale, HeaderMap),
    ApiJson(body): ApiJson<UserRegisterDto>,
) -> Result<Response, Problem> {
    let format = Format::negotiate(&headers)?;
    let raw = RawRegistration {
        email: body.email,
        initials: body.initials,
        password: body.password,
        accepted_privacy_version: body.accepted_privacy_version,
    };
    let view = register(&queries, &commands, &ids, &raw, locale.0).await?;
    let mut response = format.item(&view);
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

/// The route of the registration; `S` is the application state that holds the buses and the
/// identifier generator.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
    Arc<dyn UuidGenerator>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(create_user))
}

#[cfg(test)]
mod tests;
