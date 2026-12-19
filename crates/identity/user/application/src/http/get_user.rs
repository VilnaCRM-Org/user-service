//! `GET /api/users/{id}`.

pub mod document;

use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use shared_application::http::{ApiPath, Problem};
use shared_domain::QueryBus;

use crate::http::caller::Caller;
use crate::problem::of_read;
use crate::query::get_user::GetUser;
use document::{Format, OwnUserOutput};

/// Returns the record of the caller.
///
/// # Errors
///
/// 406 for a format other than JSON and JSON-LD, 404 when nobody has the identifier, 403 for the
/// record of another user.
#[utoipa::path(
    get,
    path = "/users/{id}",
    operation_id = "api_users_id_get",
    tag = "User",
    summary = "Retrieves a User resource.",
    description = "Retrieves a User resource.",
    params(
        ("id" = String, Path, description = "User identifier", format = Uuid, example = "018dd6ba-e901-7a8c-b27d-65d122caca6b")
    ),
    responses(
        (status = 200, description = "User returned", body = OwnUserOutput, content_type = "application/json"),
        (status = 401, description = "Unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = 403, description = "Access denied", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "User not found", body = Problem, content_type = "application/problem+json"),
        (status = 406, description = "Not acceptable", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
        (status = "default", description = "Problem response.", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn get_user(
    State(queries): State<Arc<dyn QueryBus>>,
    Caller(principal): Caller,
    ApiPath(id): ApiPath<String>,
    headers: HeaderMap,
) -> Result<Response, Problem> {
    let format = Format::negotiate(&headers)?;
    let query = GetUser {
        id,
        caller: Some(principal),
    };
    let view = queries.ask(query).await.map_err(of_read)?;
    Ok(format.item(&view))
}

#[cfg(test)]
mod tests;
