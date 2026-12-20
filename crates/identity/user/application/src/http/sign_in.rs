//! `POST /api/signin`.

pub mod body;
pub mod cookie;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse as _, Response};
use serde::Serialize;
use shared_application::http::{ClientDetails, Problem, ValidatedJson};
use shared_domain::Clock;
use user_domain::session::ClientContext;

use crate::command::sign_in::{SignInHandler, SignInRequest, SignedIn};
use crate::problem::sign_in::of_sign_in;
use body::SignInBody;
use cookie::AuthCookie;

/// What the sign-in handler needs.
#[derive(Debug, Clone)]
pub struct SignInState {
    /// Signs users in.
    pub handler: Arc<SignInHandler>,
    /// The lifetime of the cookie of the access token.
    pub cookie: AuthCookie,
    /// Tells when the cookie starts.
    pub clock: Arc<dyn Clock>,
}

/// How a sign-in ended, as the client reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignInOutput {
    /// Whether a second factor is still due.
    #[serde(rename = "2fa_enabled")]
    pub two_factor_enabled: bool,
    /// The access token; absent while a second factor is due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    /// The refresh token; absent while a second factor is due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// The identifier of the step that waits for the second factor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_session_id: Option<String>,
}

impl SignInOutput {
    /// The answer of a sign-in that ended as `signed_in`.
    #[must_use]
    pub fn of(signed_in: &SignedIn) -> Self {
        match signed_in {
            SignedIn::Tokens(tokens) => Self {
                two_factor_enabled: false,
                access_token: Some(tokens.access_token.clone()),
                refresh_token: Some(tokens.refresh_token.clone()),
                pending_session_id: None,
            },
            SignedIn::TwoFactorPending { pending_session_id } => Self {
                two_factor_enabled: true,
                access_token: None,
                refresh_token: None,
                pending_session_id: Some(pending_session_id.clone()),
            },
        }
    }
}

impl SignInRequest {
    /// The request of a body that passed its rules, from `client`.
    #[must_use]
    pub fn of_body(body: SignInBody, client: ClientDetails) -> Self {
        Self {
            email: body.email,
            password: body.password,
            remember_me: body.remember_me,
            client: ClientContext {
                ip_address: client.ip_address,
                user_agent: client.user_agent,
            },
        }
    }
}

/// Signs a user in with an e-mail address and a password.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not JSON, 422 for a body that breaks
/// its rules, 401 for wrong credentials, 423 while the account is locked, 503 while the lockout
/// cannot be checked.
#[utoipa::path(
    post,
    path = "/signin",
    operation_id = "signin_http",
    tag = "Authentication",
    summary = "Sign in with email and password",
    description = "Authenticates user credentials and returns access/refresh tokens or a pending 2FA session.",
    request_body(
        content(
            (SignInBody = "application/json"),
            (SignInBody = "application/graphql"),
            (SignInBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Sign-in succeeded"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid credentials"),
        (status = 423, description = "Account is temporarily locked"),
        (status = 429, description = "Too many sign-in attempts", body = Problem, content_type = "application/problem+json"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 503, description = "The lockout cannot be checked", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn signin_http(
    State(state): State<SignInState>,
    client: ClientDetails,
    ValidatedJson(body): ValidatedJson<SignInBody>,
) -> Response {
    let request = SignInRequest::of_body(body, client);
    match state.handler.sign_in(&request).await {
        Ok(signed_in) => succeeded(&state, &request, &signed_in),
        Err(error) => of_sign_in(error).into_response(),
    }
}

/// The 200 answer of a sign-in, with the auth cookie when tokens were issued.
fn succeeded(state: &SignInState, request: &SignInRequest, signed_in: &SignedIn) -> Response {
    let mut response = (StatusCode::OK, Json(SignInOutput::of(signed_in))).into_response();
    if let SignedIn::Tokens(tokens) = signed_in
        && let Some(cookie) =
            state
                .cookie
                .header(&tokens.access_token, request.remember_me, state.clock.now())
    {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}

#[cfg(test)]
mod tests;
