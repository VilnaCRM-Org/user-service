//! `POST /api/signout/all`.

pub mod body;

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ClientDetails, Problem};
use shared_domain::Clock;

use super::caller::Caller;
use super::sign_out::cookie::cleared_response;
use crate::command::sign_out_all::SignOutAllHandler;
use crate::problem::sign_out::of_sign_out;

/// What the sign-out-all handler needs.
#[derive(Debug, Clone)]
pub struct SignOutAllState {
    /// Signs the caller out of every session.
    pub handler: Arc<SignOutAllHandler>,
    /// Tells when the cookie is cleared.
    pub clock: Arc<dyn Clock>,
}

/// Revokes all sessions and refresh tokens of the caller, and clears the session cookie.
///
/// The body is none, an empty one or a JSON object; the members of the object are ignored.
///
/// # Errors
///
/// 400 for a body that is not JSON or not an object (`null` included), 401 for a request without
/// a user token.
#[utoipa::path(
    post,
    path = "/signout/all",
    operation_id = "signout_all_http",
    tag = "Authentication",
    summary = "Sign out from all sessions (all devices)",
    description = "Revokes all sessions and refresh tokens for the authenticated user, clears the session cookie.",
    request_body(
        content(
            (body::SignOutAllBody = "application/json"),
            (body::SignOutAllBody = "application/graphql"),
            (body::SignOutAllBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 204, description = "Signed out from all sessions successfully"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required"),
        (status = 422, description = "Validation error"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn signout_all_http(
    State(state): State<SignOutAllState>,
    Caller(caller): Caller,
    client: ClientDetails,
    request_body: Bytes,
) -> Response {
    if let Err(problem) = super::sign_out::body::assert_object_body(&request_body) {
        return problem.into_response();
    }
    match state
        .handler
        .sign_out_all(&caller, &client.ip_address)
        .await
    {
        Ok(()) => cleared_response(state.clock.now()),
        Err(error) => of_sign_out(error).into_response(),
    }
}
