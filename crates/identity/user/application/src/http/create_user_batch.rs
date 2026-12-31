//! `POST /api/users/batch`.

pub mod input;

use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use serde_json::Value;
use shared_application::http::{ApiJson, Problem, ValidationProblem};
use shared_application::i18n::RequestLocale;
use shared_domain::{CommandBus, Locale, QueryBus, UuidGenerator};
use user_domain::access_token::{ROLE_SERVICE, SCOPE_USERS_CREATE};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::create_user::CreateUser;
use crate::command::create_user_batch::{BatchOutcome, CreateUserBatch};
use crate::http::caller::Caller;
use crate::http::get_user::document::UserOutput;
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::{access_denied, insufficient_scope_users_create, of_create, of_read};
use crate::query::email_taken::EmailTaken;
use input::{Entries, check_entries, check_shape};

/// What the batch registration needs from the application state.
#[derive(Debug, Clone)]
pub struct BatchState {
    /// The query bus, to ask whether an address is taken.
    pub queries: Arc<dyn QueryBus>,
    /// The command bus, to register the batch.
    pub commands: Arc<dyn CommandBus>,
    /// The identifiers of the new accounts.
    pub ids: Arc<dyn UuidGenerator>,
    /// The largest number of users in one batch (`USER_BATCH_MAX_SIZE`).
    pub max_size: usize,
}

/// The body of a batch registration.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::UserRegisterBatchDto)]
pub struct UserRegisterBatchDto {
    /// The users to register.
    #[serde(default)]
    #[schema(required = true, value_type = Vec<UserRegisterBatchEntryDto>, min_items = 1)]
    pub users: Vec<Value>,
}

/// One user of a batch, as the contract documents it; [`input`] reads and checks the entries. A batch
/// is sent by a service and not by the visitor, so it records no consent.
#[derive(Debug, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::UserRegisterBatchEntryDto)]
pub struct UserRegisterBatchEntryDto {
    /// The e-mail address of the account.
    #[schema(
        required = true,
        format = "email",
        max_length = 255,
        example = "create-user@example.com"
    )]
    pub email: String,
    /// The initials of the owner.
    #[schema(
        required = true,
        max_length = 255,
        pattern = r"^(?!\d)[^\u0000]*\S[^\u0000]*$",
        example = "Create User"
    )]
    pub initials: String,
    /// The password of the account.
    #[schema(
        required = true,
        min_length = 8,
        max_length = 64,
        pattern = r"^(?=[^\u0000]*[0-9])(?=[^\u0000]*[A-Z])[^\u0000]{8,64}$",
        example = "CreatePass1!"
    )]
    pub password: String,
}

/// Validates the batch as the PHP validators did and registers it over the buses; the confirmation
/// mails are in the language `locale`.
///
/// # Errors
///
/// The 422 problem of the first stage that finds violations: the batch rules first, then the rules
/// of every entry together; the 400 problem of an entry whose initials or password are not text;
/// the 409 problem of an address that another registration took in between; the 500 problem when
/// the registration cannot be stored.
pub async fn register(
    state: &BatchState,
    users: &[Value],
    locale: Locale,
) -> Result<Vec<UserOutput>, Problem> {
    let BatchState {
        queries,
        commands,
        ids,
        max_size,
    } = state;
    check_shape(users, *max_size).map_err(Problem::validation_failed)?;
    let entries = Entries::read(users);
    let mut taken = Vec::with_capacity(entries.len());
    for email in entries.emails() {
        taken.push(
            queries
                .ask(EmailTaken {
                    email: email.to_owned(),
                })
                .await
                .map_err(of_read)?,
        );
    }
    let valid = check_entries(&entries, &taken)?;
    let outcome = BatchOutcome::new();
    let command = CreateUserBatch {
        users: valid
            .into_iter()
            .map(|entry| {
                CreateUser::new(ids.generate(), &entry.email, entry.initials, entry.password)
                    .with_locale(locale)
            })
            .collect(),
        outcome: outcome.clone(),
    };
    commands.dispatch(command).await.map_err(of_create)?;
    Ok(outcome
        .take()
        .unwrap_or_default()
        .iter()
        .map(UserOutput::from)
        .collect())
}

/// Registers many users in one call; the whole batch is stored or none of it.
///
/// # Errors
///
/// 415 for a body of another media type, 403 for a caller without the role `ROLE_SERVICE`, 403
/// `insufficient_scope` (with the `WWW-Authenticate` challenge) for a service token without the
/// scope `users:create`, 400 for a
/// body that is not the expected JSON, 422 for a batch or an entry that breaks a rule, 409 for an
/// address that was taken meanwhile.
#[utoipa::path(
    post,
    path = "/users/batch",
    operation_id = "create_batch_http",
    tag = "User",
    summary = "Creates a User resource.",
    description = "Creates a User resource. Requires the role ROLE_SERVICE and, in the client_credentials access token, the scope `users:create` (request it with `scope=users:create` at `POST /api/oauth/token`). A service token without the scope is refused with 403 and `WWW-Authenticate: Bearer error=\"insufficient_scope\", scope=\"users:create\"`.",
    request_body(content = UserRegisterBatchDto, content_type = "application/json"),
    responses(
        (status = 201, description = "Users returned", body = Vec<UserOutput>, content_type = "application/json"),
        (status = 400, description = "Bad request", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Conflict", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "Too many requests: a short limit of the client (no `code`), or the day has fewer sign-up mails left than the batch needs, for everyone or for one address, which `code` names", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn create_batch_http(
    State(state): State<BatchState>,
    RequestLocale(locale): RequestLocale,
    Caller(principal): Caller,
    ApiJson(body): ApiJson<UserRegisterBatchDto>,
) -> Result<Response, Problem> {
    if !principal.has_role(ROLE_SERVICE) {
        return Err(access_denied());
    }
    if !principal.has_scope(SCOPE_USERS_CREATE) {
        return Ok(insufficient_scope_users_create());
    }
    let users = register(&state, &body.users, locale).await?;
    let mut response = Json(users).into_response();
    *response.status_mut() = StatusCode::CREATED;
    Ok(response)
}

/// The route of the batch registration; `S` is the application state that holds the
/// [`BatchState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    BatchState: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(create_batch_http))
}

#[cfg(test)]
mod tests;
