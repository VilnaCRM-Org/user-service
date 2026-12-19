//! `DELETE /api/users/{id}`.

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use shared_application::http::{ApiPath, Problem};
use shared_domain::CommandBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::delete_user::DeleteUser;
use crate::http::caller::Caller;
use crate::problem::of_delete;

/// Removes the record of the caller, with its sessions and tokens.
///
/// # Errors
///
/// 404 when nobody has the identifier, 403 for the record of another user.
#[utoipa::path(
    delete,
    path = "/users/{id}",
    operation_id = "api_users_id_delete",
    tag = "User",
    summary = "Removes the User resource.",
    description = "Removes the User resource.",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6d")
    ),
    responses(
        (status = 204, description = "User resource deleted"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User not found", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn delete_user(
    State(commands): State<Arc<dyn CommandBus>>,
    Caller(principal): Caller,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, Problem> {
    commands
        .dispatch(DeleteUser {
            id,
            caller: Some(principal),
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
    OpenApiRouter::new().routes(routes!(delete_user))
}

#[cfg(test)]
mod tests;
