//! Route guards that run before a handler (PHP `InvalidUuidRequestListener`).

use axum::extract::{RawPathParams, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};

use super::problem::Problem;

const USERS_PREFIX: &str = "/api/users/";
const ID_PARAMETER: &str = "id";
const UUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// Answers the 404 problem when a route under `/api/users/` has an `id` that is no UUID.
///
/// Install it with `Router::route_layer`, because only a matched route has path parameters.
pub async fn reject_invalid_user_id(
    params: RawPathParams,
    request: Request,
    next: Next,
) -> Response {
    let invalid = request.uri().path().starts_with(USERS_PREFIX)
        && params
            .iter()
            .any(|(name, value)| name == ID_PARAMETER && !is_uuid(value));
    if invalid {
        Problem::not_found().into_response()
    } else {
        next.run(request).await
    }
}

/// Whether `value` is five groups of 8, 4, 4, 4 and 12 hexadecimal digits.
#[must_use]
pub fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == UUID_GROUPS.len()
        && groups.iter().zip(UUID_GROUPS).all(|(group, length)| {
            group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

#[cfg(test)]
mod tests;
