//! `POST /api/signout`.

pub mod body;
pub mod cookie;

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ClientDetails, Problem};
use shared_domain::Clock;

use super::caller::Caller;
use crate::command::sign_out::SignOutHandler;
use crate::problem::sign_out::of_sign_out;

/// What the sign-out handlers need.
#[derive(Debug, Clone)]
pub struct SignOutState {
    /// Signs the caller out of its current session.
    pub handler: Arc<SignOutHandler>,
    /// Tells when the cookie is cleared.
    pub clock: Arc<dyn Clock>,
}

/// Revokes the current session and all its refresh tokens, and clears the session cookie.
///
/// The body is none, an empty one or a JSON object; the members of the object are ignored, as the
/// PHP input is an empty object that the clients fill with whatever they have at hand.
///
/// # Errors
///
/// 400 for a body that is not JSON or not an object (`null` included), 401 for a request without
/// a user token that names a session.
#[utoipa::path(
    post,
    path = "/signout",
    operation_id = "signout_http",
    tag = "Authentication",
    summary = "Sign out (logout) from current session",
    description = "Revokes the current session and all associated refresh tokens, clears the session cookie.",
    request_body(
        content(
            (body::SignOutBody = "application/json"),
            (body::SignOutBody = "application/graphql"),
            (body::SignOutBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 204, description = "Signed out successfully"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn signout_http(
    State(state): State<SignOutState>,
    Caller(caller): Caller,
    client: ClientDetails,
    request_body: Bytes,
) -> Response {
    if let Err(problem) = body::assert_object_body(&request_body) {
        return problem.into_response();
    }
    match state.handler.sign_out(&caller, &client.ip_address).await {
        Ok(()) => cookie::cleared_response(state.clock.now()),
        Err(error) => of_sign_out(error).into_response(),
    }
}

#[cfg(test)]
mod tests;
