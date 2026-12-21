//! `POST /api/passkeys/signin/options` and `POST /api/passkeys/signin/complete`.

pub mod input;

use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse as _, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_application::http::problem::Violation;
use shared_application::http::{ApiJson, ClientDetails, Problem};
use shared_domain::Clock;
use user_domain::session::ClientContext;
use utoipa::ToSchema;
use utoipa::openapi::{RefOr as OpenRefOr, Schema as OpenSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::passkey_sign_up::{collection, no_credential, non_empty_object};
use crate::command::passkey_sign_in::{
    CompletePasskeySignIn, PasskeySignInHandler, PasskeySignedIn, StartPasskeySignIn,
};
use crate::http::sign_in::cookie::AuthCookie;
use crate::problem::passkey_sign_in::{PasskeySignInRejection, of_passkey_sign_in};
use input::{check_complete, check_options};

/// What the passkey sign-in routes need.
#[derive(Debug, Clone)]
pub struct PasskeySignInState {
    /// Signs users in with a passkey.
    pub handler: Arc<PasskeySignInHandler>,
    /// The lifetime of the cookie of the access token.
    pub cookie: AuthCookie,
    /// Tells when the cookie starts.
    pub clock: Arc<dyn Clock>,
}

/// The body of the first step (`PasskeySignInOptionsDto`).
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(as = EmptyResponse::PasskeySignInOptionsDto)]
pub struct PasskeySignInOptionsBody {
    /// The e-mail address of the account.
    #[serde(default)]
    #[schema(required = true, format = "email", min_length = 1, max_length = 255)]
    pub email: String,
    /// Whether to stay signed in for longer.
    #[serde(default)]
    #[schema(default = false)]
    pub remember_me: bool,
}

/// The body of the second step (`PasskeySignInCompleteDto`).
#[derive(Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(as = EmptyResponse::PasskeySignInCompleteDto)]
pub struct PasskeySignInCompleteBody {
    /// The identifier of the challenge that the first step answered.
    #[serde(default)]
    #[schema(
        required = true,
        min_length = 1,
        max_length = 255,
        pattern = r"^[^\u0000]+$"
    )]
    pub challenge_id: String,
    /// The assertion the authenticator made, as the browser produced it.
    #[serde(default = "no_credential", deserialize_with = "collection")]
    #[schema(required = true, schema_with = assertion_schema)]
    pub credential: Value,
}

impl std::fmt::Debug for PasskeySignInCompleteBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeySignInCompleteBody")
            .field("challenge_id", &self.challenge_id)
            .finish_non_exhaustive()
    }
}

/// The schema of the assertion of the sign-in.
fn assertion_schema() -> utoipa::openapi::Object {
    non_empty_object("The assertion the authenticator made, as the browser produced it.")
}

/// What the first step answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeySignInOptionsOutput {
    /// The identifier of the challenge, which the second step sends back.
    pub challenge_id: String,
    /// The WebAuthn request options.
    #[schema(value_type = Object)]
    pub public_key: Value,
}

/// What the second step answers for an account without a second factor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeySignInTokensOutput {
    /// Always `false`: no second factor is due.
    #[serde(rename = "2fa_enabled")]
    pub two_factor_enabled: bool,
    /// The access token.
    pub access_token: String,
    /// The refresh token.
    pub refresh_token: String,
}

/// What the second step answers for an account with a second factor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeySignInPendingOutput {
    /// Always `true`: the second factor is due.
    #[serde(rename = "2fa_enabled")]
    pub two_factor_enabled: bool,
    /// The identifier of the step that waits for the second factor.
    pub pending_session_id: String,
}

// What the second step answers: the tokens of the new session, or the step that waits for the
// second factor. The variants stay without doc comments, which the schema would wrap around them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(untagged)]
#[expect(
    missing_docs,
    reason = "a doc comment on a variant wraps its schema in an `allOf`, which the contract snapshot does not have"
)]
pub enum PasskeySignInOutput {
    Tokens(#[schema(inline)] PasskeySignInTokensOutput),
    Pending(#[schema(inline)] PasskeySignInPendingOutput),
}

/// The answer of a sign-in that may wait for a second factor, as the contract documents it.
///
/// The two members of the `oneOf` have no texts: a member that differs from the documented one in
/// any word counts as a new member for a client that compares contracts.
#[derive(Debug)]
pub struct SignInAnswer;

impl utoipa::PartialSchema for SignInAnswer {
    fn schema() -> OpenRefOr<OpenSchema> {
        OpenRefOr::T(OpenSchema::OneOf(sign_in_answer_schema()))
    }
}

impl ToSchema for SignInAnswer {}

/// The schema of [`SignInAnswer`].
fn sign_in_answer_schema() -> utoipa::openapi::OneOf {
    use utoipa::openapi::{ObjectBuilder, OneOfBuilder, Type};

    let flag = |value: bool| {
        ObjectBuilder::new()
            .schema_type(Type::Boolean)
            .enum_values(Some([value]))
    };
    let text = || ObjectBuilder::new().schema_type(Type::String);
    OneOfBuilder::new()
        .item(
            ObjectBuilder::new()
                .schema_type(Type::Object)
                .property("2fa_enabled", flag(false))
                .property("access_token", text())
                .property("refresh_token", text())
                .required("2fa_enabled")
                .required("access_token")
                .required("refresh_token"),
        )
        .item(
            ObjectBuilder::new()
                .schema_type(Type::Object)
                .property("2fa_enabled", flag(true))
                .property("pending_session_id", text())
                .required("2fa_enabled")
                .required("pending_session_id"),
        )
        .build()
}

impl PasskeySignInOutput {
    /// The answer of a sign-in that ended as `signed_in`.
    #[must_use]
    pub fn of(signed_in: &PasskeySignedIn) -> Self {
        match signed_in {
            PasskeySignedIn::Tokens { tokens, .. } => Self::Tokens(PasskeySignInTokensOutput {
                two_factor_enabled: false,
                access_token: tokens.access_token.clone(),
                refresh_token: tokens.refresh_token.clone(),
            }),
            PasskeySignedIn::TwoFactorPending { pending_session_id } => {
                Self::Pending(PasskeySignInPendingOutput {
                    two_factor_enabled: true,
                    pending_session_id: pending_session_id.clone(),
                })
            }
        }
    }
}

impl StartPasskeySignIn {
    /// The request of a body that passed its rules.
    #[must_use]
    pub fn of_body(body: PasskeySignInOptionsBody) -> Self {
        Self {
            email: body.email,
            remember_me: body.remember_me,
        }
    }
}

impl CompletePasskeySignIn {
    /// The request of a body that passed its rules, from `client`.
    #[must_use]
    pub fn of_body(body: PasskeySignInCompleteBody, client: ClientDetails) -> Self {
        Self {
            challenge_id: body.challenge_id,
            credential: body.credential,
            client: ClientContext {
                ip_address: client.ip_address,
                user_agent: client.user_agent,
            },
        }
    }
}

/// Starts a passkey sign-in: answers the WebAuthn request options, the same for an address with
/// an account and one without.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON, 422 for input
/// that breaks a rule, 503 while passkeys are closed to production traffic.
#[utoipa::path(
    post,
    path = "/passkeys/signin/options",
    operation_id = "passkey_signin_options_http",
    tag = "Authentication",
    summary = "Start passkey sign in",
    description = "Creates WebAuthn public key request options for username-first passkey sign in.",
    request_body(
        content(
            (PasskeySignInOptionsBody = "application/json"),
            (PasskeySignInOptionsBody = "application/graphql"),
            (PasskeySignInOptionsBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey request options generated", body = inline(PasskeySignInOptionsOutput), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
    security(),
)]
pub async fn passkey_signin_options_http(
    State(state): State<PasskeySignInState>,
    ApiJson(body): ApiJson<PasskeySignInOptionsBody>,
) -> Response {
    if let Err(violations) = check_options(&body.email) {
        return invalid(violations);
    }
    match state
        .handler
        .start(&StartPasskeySignIn::of_body(body))
        .await
    {
        Ok(started) => Json(PasskeySignInOptionsOutput {
            challenge_id: started.challenge_id,
            public_key: started.public_key,
        })
        .into_response(),
        Err(error) => of_passkey_sign_in(error).into_response(),
    }
}

/// Completes a passkey sign-in: verifies the assertion and answers the tokens, with the cookie of
/// the access token, or the pending second-factor step, without a cookie.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON or a
/// credential that is not an assertion, 401 for a challenge that is not usable or a credential that
/// does not verify, 422 for input that breaks a rule, 423 for a locked account, 503 while passkeys
/// are closed to production traffic or the lockout store is down.
#[utoipa::path(
    post,
    path = "/passkeys/signin/complete",
    operation_id = "passkey_signin_complete_http",
    tag = "Authentication",
    summary = "Complete passkey sign in",
    description = "Verifies WebAuthn assertion, updates the stored credential counter, and issues tokens.",
    request_body(
        content(
            (PasskeySignInCompleteBody = "application/json"),
            (PasskeySignInCompleteBody = "application/graphql"),
            (PasskeySignInCompleteBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey sign-in completed", body = inline(SignInAnswer), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid passkey credential or challenge"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready", body = Problem, content_type = "application/problem+json"),
        (status = 423, description = "Account is temporarily locked", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
    security(),
)]
pub async fn passkey_signin_complete_http(
    State(state): State<PasskeySignInState>,
    client: ClientDetails,
    ApiJson(body): ApiJson<PasskeySignInCompleteBody>,
) -> Response {
    if let Err(violations) = check_complete(&body.challenge_id, &body.credential) {
        return invalid(violations);
    }
    let request = CompletePasskeySignIn::of_body(body, client);
    match state.handler.complete(&request).await {
        Ok(signed_in) => succeeded(&state, &signed_in),
        Err(error) => of_passkey_sign_in(error).into_response(),
    }
}

/// The 422 answer of input that breaks a rule.
fn invalid(violations: Vec<Violation>) -> Response {
    PasskeySignInRejection::new(Problem::validation_failed(violations), None).into_response()
}

/// The answer of a sign-in that succeeded: the cookie goes with the tokens, not with the step that
/// waits for the second factor.
fn succeeded(state: &PasskeySignInState, signed_in: &PasskeySignedIn) -> Response {
    let mut response = (StatusCode::OK, Json(PasskeySignInOutput::of(signed_in))).into_response();
    if let PasskeySignedIn::Tokens {
        tokens,
        remember_me,
    } = signed_in
        && let Some(cookie) =
            state
                .cookie
                .header(&tokens.access_token, *remember_me, state.clock.now())
    {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}

/// The routes of the passkey sign-in; `S` is the application state that holds the
/// [`PasskeySignInState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    PasskeySignInState: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(passkey_signin_options_http))
        .routes(routes!(passkey_signin_complete_http))
}

#[cfg(test)]
mod tests;
