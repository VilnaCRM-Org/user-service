//! `PATCH /api/users/{id}`, and the flow that `PUT` and the mutation `updateUser` share.
//!
//! The record is read first, so a missing user is a 404 for any signed-in caller and another
//! user's record a 403, before the body is looked at. The input is then checked as a whole (422),
//! resolved (400 for a null or blank field of a `PATCH`) and handed to the command, which answers
//! for the proofs the change owes (400 for a wrong current password, 403 or 401 for the step-up of
//! an address change). The answer is the account as it is after the update.

pub mod input;

use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{FromRef, FromRequest as _, FromRequestParts, Request};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::response::Response;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use shared_application::http::{ApiPath, ClientDetails, Problem, ValidationProblem, nul};
use shared_application::i18n::RequestLocale;
use shared_domain::{CommandBus, Locale, QueryBus};
use std::convert::Infallible;
use user_domain::access_token::Principal;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::update_user::UpdateUser;
use crate::http::caller::Caller;
use crate::http::get_user::document::{Format, OwnUserOutput};
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::of_read;
use crate::problem::update_user::{UpdateRejection, of_update};
use crate::query::email_taken_by_other::EmailTakenByOther;
use crate::query::get_user::{GetUser, UserView};
use input::{Field, Mode, Resolved, Sent, check, resolve, resolve_patch};

/// The two buses of the update, taken from the application state, and the client that asks.
#[derive(Debug, Clone)]
pub struct UpdateBuses {
    /// Reads the record and checks the address.
    pub queries: Arc<dyn QueryBus>,
    /// Takes the update.
    pub commands: Arc<dyn CommandBus>,
    /// The client of the request, whose network the lockout of a wrong current password counts.
    pub client: ClientDetails,
    /// The language of the request, which the mails of an address change are in.
    pub locale: Locale,
}

impl<S> FromRequestParts<S> for UpdateBuses
where
    S: Send + Sync,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
{
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> {
        let queries = FromRef::from_ref(state);
        let commands = FromRef::from_ref(state);
        async move {
            let Ok(client) = ClientDetails::from_request_parts(parts, state).await;
            let Ok(RequestLocale(locale)) = RequestLocale::from_request_parts(parts, state).await;
            Ok(Self {
                queries,
                commands,
                client,
                locale,
            })
        }
    }
}

/// The body of a `PATCH`: every member is optional.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = User::UserPatchDto::jsonMergePatch)]
pub struct UserPatchDto {
    /// The e-mail address of the account.
    #[serde(default)]
    #[schema(value_type = String, format = "email", max_length = 255, example = "update-user@example.com")]
    pub email: Field,
    /// The initials of the owner.
    #[serde(default)]
    #[schema(value_type = String, max_length = 255, pattern = r"^(?!\d)[^\u0000]*\S[^\u0000]*$", example = "Update User")]
    pub initials: Field,
    /// The current password.
    #[serde(default, rename = "oldPassword")]
    #[schema(value_type = String, max_length = 255, pattern = r"^[^\u0000]*\S[^\u0000]*$", example = "Password1!")]
    pub old_password: Field,
    /// The new password.
    #[serde(default, rename = "newPassword")]
    #[schema(value_type = String, max_length = 64, pattern = r"^(?=[^\u0000]*[0-9])(?=[^\u0000]*[A-Z])[^\u0000]{8,64}$", example = "Password1!")]
    pub new_password: Field,
    /// The second-factor code, for a change of the address of an account with two-factor
    /// authentication.
    #[serde(default, rename = "twoFactorCode")]
    #[schema(value_type = Option<String>, max_length = 32, pattern = r"^[^\u0000]*$", example = "123456")]
    pub two_factor_code: Field,
}

impl UserPatchDto {
    fn sent(&self) -> Sent {
        Sent {
            email: self.email.value(),
            initials: self.initials.value(),
            old_password: self.old_password.value(),
            new_password: self.new_password.value(),
            two_factor_code: self.two_factor_code.value(),
        }
    }

    /// The first member that is an explicit null, in the order the PHP checks read them.
    fn first_null(&self) -> Option<&'static str> {
        [
            ("email", &self.email),
            ("initials", &self.initials),
            ("oldPassword", &self.old_password),
            ("newPassword", &self.new_password),
        ]
        .into_iter()
        .find_map(|(name, field)| field.is_null().then_some(name))
    }
}

/// The body of a request, read after the record: the problem of a body that is not the expected
/// JSON is the same as for every other operation, the 415 problem of a media type that is not JSON
/// included.
///
/// The body must be a JSON object: serde would read an array as a struct whose members are all
/// absent, so `[]` would be an empty `PATCH`. A string of the body that holds U+0000 is a 422 that
/// names the member, as for the other operations (see [`shared_application::http::nul`]).
///
/// # Errors
///
/// The 415 problem of a request without a JSON media type, the 400 problem of a body that is not
/// a JSON object or does not fit `T`, the 422 problem of a string with U+0000.
pub async fn parse_body<T: DeserializeOwned>(
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<T, Problem> {
    read_json::<serde_json::Map<String, serde_json::Value>>(headers, body).await?;
    let value = read_json::<T>(headers, body).await?;
    let violations = nul::json_violations(body);
    if violations.is_empty() {
        Ok(value)
    } else {
        Err(Problem::validation_failed(violations))
    }
}

/// `body` as a `T`, by the rules of the JSON extractor of axum.
async fn read_json<T: DeserializeOwned>(headers: &HeaderMap, body: &Bytes) -> Result<T, Problem> {
    let mut request = Request::new(Body::from(body.clone()));
    *request.headers_mut() = headers.clone();
    let Json(value) = Json::<T>::from_request(request, &()).await?;
    Ok(value)
}

/// Reads the record that is updated for `caller`.
///
/// # Errors
///
/// The 404 problem when nobody has the identifier, the 403 problem for another user's record.
pub async fn read_target(
    queries: &Arc<dyn QueryBus>,
    caller: &Principal,
    id: &str,
) -> Result<UserView, Problem> {
    queries
        .ask(GetUser {
            id: id.to_owned(),
            caller: Some(caller.clone()),
        })
        .await
        .map_err(of_read)
}

/// The checked input of an update, resolved into the values of the command.
///
/// # Errors
///
/// The 422 problem with every violation, the 400 problem of a null or blank field of a `PATCH`,
/// and the 500 problem when the lookup of the address fails.
pub async fn validated(
    queries: &Arc<dyn QueryBus>,
    target: &UserView,
    mode: Mode,
    sent: Sent,
    first_null: Option<&'static str>,
) -> Result<Resolved, Problem> {
    let taken = match sent
        .email
        .as_deref()
        .filter(|email| !email.trim().is_empty())
    {
        Some(email) => queries
            .ask(EmailTakenByOther {
                email: email.to_owned(),
                except_user_id: target.id.clone(),
            })
            .await
            .map_err(of_read)?,
        None => false,
    };
    check(mode, &sent, taken).map_err(Problem::validation_failed)?;
    if matches!(mode, Mode::Patch) {
        resolve_patch(sent, first_null)
    } else {
        Ok(resolve(sent))
    }
}

/// Applies the resolved update to `target` and returns the account as it is afterwards.
///
/// # Errors
///
/// The rejection of a failed update; see [`of_update`].
pub async fn apply(
    buses: &UpdateBuses,
    caller: Principal,
    target: &UserView,
    resolved: Resolved,
) -> Result<UserView, UpdateRejection> {
    let command = UpdateUser {
        id: target.id.clone(),
        caller: caller.clone(),
        locale: buses.locale,
        email: resolved.email.unwrap_or_else(|| target.email.clone()),
        initials: resolved.initials,
        new_password: resolved.new_password,
        old_password: resolved.old_password,
        two_factor_code: resolved.two_factor_code,
        client_address: buses.client.ip_address.clone(),
    };
    buses.commands.dispatch(command).await.map_err(of_update)?;
    Ok(read_target(&buses.queries, &caller, &target.id).await?)
}

/// Updates the record of the caller with the fields that the body holds.
///
/// # Errors
///
/// 406 for a format other than JSON and JSON-LD, 404 when nobody has the identifier, 403 for the
/// record of another user, 415 for a body of another media type, 400 for a body that is not the expected JSON, a null or blank field or
/// a wrong current password, 422 for input that breaks a rule, 401 or 403 when the step-up of an
/// address or password change fails, 423 while the account is locked by wrong current passwords
/// or wrong second-factor codes, 503 when the lockout cannot be checked.
#[utoipa::path(
    patch,
    path = "/users/{id}",
    operation_id = "api_users_id_patch",
    tag = "User",
    summary = "Updates the User resource.",
    description = "Updates the User resource.",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6c")
    ),
    request_body(content = UserPatchDto, content_type = "application/merge-patch+json"),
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
pub async fn update_user_http(
    buses: UpdateBuses,
    Caller(principal): Caller,
    ApiPath(id): ApiPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, UpdateRejection> {
    let format = Format::negotiate(&headers)?;
    let target = read_target(&buses.queries, &principal, &id).await?;
    let dto: UserPatchDto = parse_body(&headers, &body).await?;
    let resolved = validated(
        &buses.queries,
        &target,
        Mode::Patch,
        dto.sent(),
        dto.first_null(),
    )
    .await?;
    let updated = apply(&buses, principal, &target, resolved).await?;
    Ok(format.item(&updated))
}

/// The route of the update; `S` is the application state that holds the buses.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(update_user_http))
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
