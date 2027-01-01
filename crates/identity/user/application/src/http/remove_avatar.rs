//! `DELETE /api/users/{id}/avatar`.

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use shared_application::http::{ApiPath, ClientDetails, Problem};
use shared_domain::CommandBus;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::remove_avatar::RemoveAvatar;
use crate::http::caller::Caller;
use crate::problem::avatar::of_remove;

/// Removes the picture of the caller; a user without one is answered the same.
///
/// # Errors
///
/// 404 when nobody has the identifier, 403 for the record of another user.
#[utoipa::path(
    delete,
    path = "/users/{id}/avatar",
    operation_id = "remove_avatar_http",
    tag = "User",
    summary = "Removes the profile photo",
    description = "Owner-only. Sets avatarUrl to null and deletes the stored object.",
    params(
        ("id" = String, Path, description = "User identifier", pattern = r"^[^\u0000]+$")
    ),
    responses(
        (status = 204, description = "Photo removed (also when there was none)"),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "The caller is not the owner"),
        (status = 404, description = "User not found"),
        (status = 429, description = "Too many photo changes"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn remove_avatar(
    State(commands): State<Arc<dyn CommandBus>>,
    Caller(principal): Caller,
    client: ClientDetails,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, Problem> {
    commands
        .dispatch(RemoveAvatar {
            id,
            caller: Some(principal),
            client_address: client.ip_address,
        })
        .await
        .map_err(of_remove)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The route of the removal; `S` is the application state that holds the command bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(remove_avatar))
}

#[cfg(test)]
mod tests;
