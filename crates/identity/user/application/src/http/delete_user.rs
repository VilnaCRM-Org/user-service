//! `DELETE /api/users/{id}`.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use shared_application::http::{ApiPath, ClientDetails, Problem};
use shared_domain::CommandBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::delete_user::DeleteUser;
use crate::http::caller::Caller;
use crate::http::step_up_body::{StepUpBody, two_factor_code};
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::of_delete;

/// Removes the record of the caller, with its sessions and tokens. The caller needs a recent
/// sign-in and, when the account has two-factor authentication on, the `twoFactorCode` of the
/// optional JSON body.
///
/// # Errors
///
/// 404 when nobody has the identifier, 403 for the record of another user, for a sign-in that is
/// not recent and for a missing second-factor code, 401 for a wrong code.
#[utoipa::path(
    delete,
    path = "/users/{id}",
    operation_id = "api_users_id_delete",
    tag = "User",
    summary = "Removes the User resource.",
    description = "Removes the User resource. Requires a recent sign-in (older than the sudo-mode window answers 403, `Re-authentication required.`) and, when two-factor authentication is enabled, a valid `twoFactorCode` in the optional JSON body (a missing code answers 403, a wrong one 401, `Invalid two-factor code.`).",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6d")
    ),
    request_body(
        content = StepUpBody,
        content_type = "application/json",
        description = "Second factor, required when two-factor authentication is enabled.",
    ),
    responses(
        (status = 204, description = "User resource deleted"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 423, description = "The second factor of the account is locked after too many wrong codes", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User not found", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied, re-authentication required or two-factor code required", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The hasher is busy, retry after the delay of Retry-After", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
    ),
)]
pub async fn delete_user(
    State(commands): State<Arc<dyn CommandBus>>,
    Caller(principal): Caller,
    client: ClientDetails,
    ApiPath(id): ApiPath<String>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    commands
        .dispatch(DeleteUser {
            id,
            caller: Some(principal),
            two_factor_code: two_factor_code(&body),
            client_address: client.ip_address,
        })
        .await
        .map_err(of_delete)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The route of the deletion; `S` is the application state that holds the command bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn CommandBus>: FromRef<S>,
{
    let router = OpenApiRouter::new().routes(routes!(delete_user));
    super::optional_bodies(router, &["/users/{id}"])
}

#[cfg(test)]
mod tests;
