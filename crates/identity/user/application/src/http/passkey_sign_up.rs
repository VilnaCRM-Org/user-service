//! `POST /api/passkeys/signup/options` and `POST /api/passkeys/signup/complete`.

pub mod input;

use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse as _, Response};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use shared_application::http::{ApiJson, ClientDetails, Problem};
use shared_application::i18n::RequestLocale;
use shared_domain::{Clock, Locale};
use user_domain::session::ClientContext;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::passkey_sign_up::{
    CompletePasskeySignUp, PasskeySignUpHandler, StartPasskeySignUp,
};
use crate::http::sign_in::cookie::AuthCookie;
use crate::http::two_factor::RetryAfterSeconds;
use crate::problem::passkey_sign_up::{PasskeySignUpRejection, of_passkey_sign_up};
use input::{check_complete, check_options};

/// What the passkey sign-up routes need.
#[derive(Debug, Clone)]
pub struct PasskeySignUpState {
    /// Signs visitors up.
    pub handler: Arc<PasskeySignUpHandler>,
    /// The lifetime of the cookie of the access token.
    pub cookie: AuthCookie,
    /// Tells when the cookie starts.
    pub clock: Arc<dyn Clock>,
}

/// The body of the first step (`PasskeySignUpOptionsDto`).
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(as = EmptyResponse::PasskeySignUpOptionsDto)]
pub struct PasskeySignUpOptionsBody {
    /// The e-mail address of the new account.
    #[serde(default)]
    #[schema(required = true, format = "email", max_length = 255)]
    pub email: String,
    /// The initials of the owner.
    #[serde(default)]
    #[schema(
        required = true,
        max_length = 255,
        pattern = r"^(?!\d)[^\u0000]*\S[^\u0000]*$"
    )]
    pub initials: String,
    /// The name the authenticator shows; the initials when blank.
    #[serde(default)]
    #[schema(max_length = 255, pattern = r"^[^\u0000]*$")]
    pub display_name: String,
}

/// The body of the second step (`PasskeySignUpCompleteDto`).
#[derive(Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(as = EmptyResponse::PasskeySignUpCompleteDto)]
pub struct PasskeySignUpCompleteBody {
    /// The identifier of the challenge that the first step answered.
    #[serde(default)]
    #[schema(
        required = true,
        min_length = 1,
        max_length = 255,
        pattern = r"^[^\u0000]+$"
    )]
    pub challenge_id: String,
    /// The credential the authenticator made, as the browser produced it.
    #[serde(default = "no_credential", deserialize_with = "collection")]
    #[schema(required = true, schema_with = credential_schema)]
    pub credential: Value,
    /// The name of the credential.
    #[serde(default)]
    #[schema(max_length = 100, pattern = r"^[^\u0000]*$")]
    pub label: String,
    /// Whether to stay signed in for longer.
    #[serde(default)]
    #[schema(default = false)]
    pub remember_me: bool,
}

impl std::fmt::Debug for PasskeySignUpCompleteBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeySignUpCompleteBody")
            .field("challenge_id", &self.challenge_id)
            .finish_non_exhaustive()
    }
}

/// The schema of a credential that is an object with at least one member, with `description`. The
/// handler answers 422 for an empty object (the rule of `Count`), so the contract states the bound.
pub(crate) fn non_empty_object(description: &str) -> utoipa::openapi::Object {
    utoipa::openapi::ObjectBuilder::new()
        .schema_type(utoipa::openapi::Type::Object)
        .min_properties(Some(1))
        .description(Some(description))
        .build()
}

/// The `2fa_enabled` of the answer of a sign-up: always `false`, as no second factor is due.
pub(crate) fn flag_off() -> utoipa::openapi::Object {
    utoipa::openapi::ObjectBuilder::new()
        .schema_type(utoipa::openapi::Type::Boolean)
        .description(Some("Always `false`: no second factor is due."))
        .enum_values(Some([false]))
        .build()
}

/// The schema of the credential of the sign-up.
pub(crate) fn credential_schema() -> utoipa::openapi::Object {
    non_empty_object("The credential the authenticator made, as the browser produced it.")
}

pub(crate) const fn no_credential() -> Value {
    Value::Array(Vec::new())
}

/// The credential is a PHP `array`: a JSON object or list; any other value is a type error.
pub(crate) fn collection<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
    match Value::deserialize(deserializer)? {
        collection @ (Value::Object(_) | Value::Array(_)) => Ok(collection),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => Err(
            serde::de::Error::custom(format!("the credential must be an object, {other} given")),
        ),
    }
}

/// What the first step answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeySignUpOptionsOutput {
    /// The identifier of the challenge, which the second step sends back.
    pub challenge_id: String,
    /// The WebAuthn creation options.
    #[schema(value_type = Object)]
    pub public_key: Value,
}

/// What the second step answers: the tokens of the new session; a new account has no second
/// factor, so no step is pending.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeySignUpTokensOutput {
    /// Always `false`: the new account has no second factor.
    #[serde(rename = "2fa_enabled")]
    #[schema(schema_with = flag_off)]
    pub two_factor_enabled: bool,
    /// The access token.
    pub access_token: String,
    /// The refresh token.
    pub refresh_token: String,
}

impl StartPasskeySignUp {
    /// The request of a body that passed its rules.
    #[must_use]
    pub fn of_body(body: PasskeySignUpOptionsBody) -> Self {
        Self {
            email: body.email,
            initials: body.initials,
            display_name: body.display_name,
        }
    }
}

impl CompletePasskeySignUp {
    /// The request of a body that passed its rules, from `client` in the language `locale`.
    #[must_use]
    pub fn of_body(body: PasskeySignUpCompleteBody, client: ClientDetails, locale: Locale) -> Self {
        Self {
            challenge_id: body.challenge_id,
            credential: body.credential,
            label: body.label,
            remember_me: body.remember_me,
            client: ClientContext {
                ip_address: client.ip_address,
                user_agent: client.user_agent,
            },
            locale,
        }
    }
}

/// Starts a passkey sign-up: answers the WebAuthn creation options for a new account.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON, 422 for input
/// that breaks a rule, 409 for an address that an account owns, 503 while passkeys are closed to
/// production traffic.
#[utoipa::path(
    post,
    path = "/passkeys/signup/options",
    operation_id = "passkey_signup_options_http",
    tag = "Authentication",
    summary = "Start passkey sign-up",
    description = "Creates WebAuthn public key creation options for a new passkey-backed account.",
    request_body(
        content(
            (PasskeySignUpOptionsBody = "application/json"),
            (PasskeySignUpOptionsBody = "application/graphql"),
            (PasskeySignUpOptionsBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey creation options generated", body = inline(PasskeySignUpOptionsOutput), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 409, description = "Email is already registered"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
    security(),
)]
pub async fn passkey_signup_options_http(
    State(state): State<PasskeySignUpState>,
    ApiJson(body): ApiJson<PasskeySignUpOptionsBody>,
) -> Result<Json<PasskeySignUpOptionsOutput>, PasskeySignUpRejection> {
    check_options(&body.email, &body.initials, &body.display_name).map_err(|violations| {
        PasskeySignUpRejection::from(Problem::validation_failed(violations))
    })?;
    let started = state
        .handler
        .start(&StartPasskeySignUp::of_body(body))
        .await
        .map_err(of_passkey_sign_up)?;
    Ok(Json(PasskeySignUpOptionsOutput {
        challenge_id: started.challenge_id,
        public_key: started.public_key,
    }))
}

/// Completes a passkey sign-up: verifies the attestation, creates the account, stores the
/// credential and answers the tokens, with the cookie of the access token.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON or a
/// credential that is not one, 401 for a challenge that is not usable or a credential that does not
/// verify, 409 for an address or a credential that is stored already, 422 for input that breaks a
/// rule, 503 while passkeys are closed to production traffic.
#[utoipa::path(
    post,
    path = "/passkeys/signup/complete",
    operation_id = "passkey_signup_complete_http",
    tag = "Authentication",
    summary = "Complete passkey sign-up",
    description = "Verifies WebAuthn attestation, creates the account, stores the passkey, and issues tokens.",
    request_body(
        content(
            (PasskeySignUpCompleteBody = "application/json"),
            (PasskeySignUpCompleteBody = "application/graphql"),
            (PasskeySignUpCompleteBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey sign-up completed", body = inline(PasskeySignUpTokensOutput), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Invalid or expired passkey challenge"),
        (status = 409, description = "Email or passkey credential is already registered"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 429, description = "Too many requests: a short limit of the client (no `code`), or a daily limit of the confirmation mails, which `code` names", body = Problem, content_type = "application/problem+json", headers(("Retry-After" = inline(RetryAfterSeconds), description = "The seconds to wait before a retry"))),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready, or the password hasher is busy; a new attempt starts from the options", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
    security(),
)]
pub async fn passkey_signup_complete_http(
    State(state): State<PasskeySignUpState>,
    client: ClientDetails,
    RequestLocale(locale): RequestLocale,
    ApiJson(body): ApiJson<PasskeySignUpCompleteBody>,
) -> Result<Response, PasskeySignUpRejection> {
    check_complete(&body.challenge_id, &body.credential, &body.label).map_err(|violations| {
        PasskeySignUpRejection::from(Problem::validation_failed(violations))
    })?;
    let request = CompletePasskeySignUp::of_body(body, client, locale);
    let tokens = state
        .handler
        .complete(&request)
        .await
        .map_err(of_passkey_sign_up)?;
    let mut response = (
        StatusCode::OK,
        Json(PasskeySignUpTokensOutput {
            two_factor_enabled: false,
            access_token: tokens.access_token.clone(),
            refresh_token: tokens.refresh_token,
        }),
    )
        .into_response();
    let cookie = state
        .cookie
        .header(&tokens.access_token, request.remember_me, state.clock.now());
    response
        .headers_mut()
        .extend(cookie.map(|cookie| (SET_COOKIE, cookie)));
    Ok(response)
}

/// The routes of the passkey sign-up; `S` is the application state that holds the
/// [`PasskeySignUpState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    PasskeySignUpState: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(passkey_signup_options_http))
        .routes(routes!(passkey_signup_complete_http))
}

#[cfg(test)]
mod tests;
