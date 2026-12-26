//! `POST /api/passkeys/register/options` and `POST /api/passkeys/register/complete`.

use std::borrow::Cow;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRef, State};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use shared_application::http::{ApiJson, ClientDetails, Problem};
use utoipa::ToSchema;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{AdditionalProperties, ObjectBuilder, Schema, Type};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::passkey_registration::{
    CompletePasskeyRegistration, PasskeyRegistrationHandler,
};
use crate::http::caller::Caller;
use crate::http::passkey_sign_up::input::check_complete;
use crate::problem::passkey_registration::{
    PasskeyRegistrationRejection, body_rejected, of_passkey_registration,
};

/// What the passkey registration routes need.
#[derive(Debug, Clone)]
pub struct PasskeyRegistrationState {
    /// Adds passkeys to the accounts of signed-in users.
    pub handler: Arc<PasskeyRegistrationHandler>,
}

/// The body of the first step (`PasskeyRegistrationOptionsDto`): none.
#[derive(Debug, Clone, Copy)]
pub struct PasskeyRegistrationOptionsBody;

impl utoipa::PartialSchema for PasskeyRegistrationOptionsBody {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .additional_properties(Some(AdditionalProperties::FreeForm(false)))
            .into()
    }
}

impl ToSchema for PasskeyRegistrationOptionsBody {
    fn name() -> Cow<'static, str> {
        Cow::Borrowed("EmptyResponse.PasskeyRegistrationOptionsDto")
    }
}

/// The schema of the credential: an object that holds at least one member.
///
/// The runtime also takes a non-empty list, because the PHP DTO types it `array`; the PHP snapshot (kept
/// byte for byte) says `object` all the same, so the schema stays what the PHP service published.
fn credential_schema() -> utoipa::openapi::Object {
    ObjectBuilder::new()
        .min_properties(Some(1))
        .description(Some(
            "The credential the authenticator made, as the browser produced it.",
        ))
        .build()
}

/// The body of the second step (`PasskeyRegistrationCompleteDto`).
#[derive(Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(as = EmptyResponse::PasskeyRegistrationCompleteDto)]
pub struct PasskeyRegistrationCompleteBody {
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
}

impl std::fmt::Debug for PasskeyRegistrationCompleteBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyRegistrationCompleteBody")
            .field("challenge_id", &self.challenge_id)
            .finish_non_exhaustive()
    }
}

const fn no_credential() -> Value {
    Value::Array(Vec::new())
}

/// The credential is a PHP `array`: a JSON object or list; any other value is a type error.
fn collection<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
    match Value::deserialize(deserializer)? {
        collection @ (Value::Object(_) | Value::Array(_)) => Ok(collection),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => Err(
            serde::de::Error::custom(format!("the credential must be an object, {other} given")),
        ),
    }
}

/// What the first step answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeyRegistrationOptionsOutput {
    /// The identifier of the challenge, which the second step sends back.
    pub challenge_id: String,
    /// The WebAuthn creation options.
    #[schema(value_type = Object)]
    pub public_key: Value,
}

/// What the second step answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct PasskeyRegistrationCredentialOutput {
    /// The credential id of the stored credential, in unpadded base64url.
    pub credential_id: String,
}

impl CompletePasskeyRegistration {
    /// The request of a body that passed its rules, from `client`.
    #[must_use]
    pub fn of_body(body: PasskeyRegistrationCompleteBody, client: ClientDetails) -> Self {
        Self {
            challenge_id: body.challenge_id,
            credential: body.credential,
            label: body.label,
            client_address: client.ip_address,
        }
    }
}

/// Whether `body` is empty or the empty JSON object (`null` is not), as the PHP `EmptyJsonObjectRequestValidator`
/// decides.
fn is_empty_body(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    let text = text.trim();
    text.is_empty()
        || serde_json::from_str::<Value>(text)
            .is_ok_and(|value| value.as_object().is_some_and(serde_json::Map::is_empty))
}

/// Starts a passkey registration: answers the WebAuthn creation options for the account of the
/// caller, who needs a recent sign-in.
///
/// # Errors
///
/// 400 for a body that is not empty, 401 without a token, 403 for a sign-in that is not recent,
/// 503 while passkeys are closed to production traffic.
#[utoipa::path(
    post,
    path = "/passkeys/register/options",
    operation_id = "passkey_register_options_http",
    tag = "Authentication",
    summary = "Start authenticated passkey registration",
    description = "Creates WebAuthn public key creation options for the authenticated user. Requires a confirmed account (an unconfirmed one answers 403, `account_unconfirmed`) and a recent sign-in (an older session answers 403, `Re-authentication required.`).",
    request_body(
        content(
            (PasskeyRegistrationOptionsBody = "application/json"),
            (PasskeyRegistrationOptionsBody = "application/graphql"),
            (PasskeyRegistrationOptionsBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey creation options generated", body = inline(PasskeyRegistrationOptionsOutput), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "The account is not confirmed (`account_unconfirmed`) or re-authentication is required", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn passkey_register_options_http(
    State(state): State<PasskeyRegistrationState>,
    Caller(principal): Caller,
    client: ClientDetails,
    body: Bytes,
) -> Result<Json<PasskeyRegistrationOptionsOutput>, PasskeyRegistrationRejection> {
    if !is_empty_body(&body) {
        return Err(body_rejected());
    }
    let started = state
        .handler
        .start(Some(&principal), &client.ip_address)
        .await
        .map_err(of_passkey_registration)?;
    Ok(Json(PasskeyRegistrationOptionsOutput {
        challenge_id: started.challenge_id,
        public_key: started.public_key,
    }))
}

/// Completes a passkey registration: verifies the attestation and stores the passkey for the
/// account of the caller.
///
/// # Errors
///
/// 415 for a body of another media type, 400 for a body that is not the expected JSON or a
/// credential that is not one, 401 without a token, for a challenge that is not usable or a
/// credential that does not verify, 409 for a credential that is stored already, 422 for input that
/// breaks a rule, 503 while passkeys are closed to production traffic.
#[utoipa::path(
    post,
    path = "/passkeys/register/complete",
    operation_id = "passkey_register_complete_http",
    tag = "Authentication",
    summary = "Complete authenticated passkey registration",
    description = "Verifies WebAuthn attestation and stores the passkey for the authenticated user. Requires a confirmed account: an unconfirmed one answers 403, `account_unconfirmed`, and the challenge stays unused.",
    request_body(
        content(
            (PasskeyRegistrationCompleteBody = "application/json"),
            (PasskeyRegistrationCompleteBody = "application/graphql"),
            (PasskeyRegistrationCompleteBody = "application/ld+json"),
        ),
        description = "The new EmptyResponse resource",
    ),
    responses(
        (status = 200, description = "Passkey registered", body = inline(PasskeyRegistrationCredentialOutput), content_type = "application/json"),
        (status = 400, description = "Invalid request payload"),
        (status = 401, description = "Authentication required or invalid passkey challenge"),
        (status = 403, description = "The account is not confirmed (`account_unconfirmed`)", body = Problem, content_type = "application/problem+json"),
        (status = 409, description = "Passkey credential is already registered"),
        (status = 415, description = "Unsupported media type", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "Validation error"),
        (status = 503, description = "Production passkey traffic disabled until monitoring is ready", body = Problem, content_type = "application/problem+json"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn passkey_register_complete_http(
    State(state): State<PasskeyRegistrationState>,
    Caller(principal): Caller,
    client: ClientDetails,
    ApiJson(body): ApiJson<PasskeyRegistrationCompleteBody>,
) -> Result<Json<PasskeyRegistrationCredentialOutput>, PasskeyRegistrationRejection> {
    check_complete(&body.challenge_id, &body.credential, &body.label).map_err(|violations| {
        PasskeyRegistrationRejection::from(Problem::validation_failed(violations))
    })?;
    let credential_id = state
        .handler
        .complete(
            Some(&principal),
            &CompletePasskeyRegistration::of_body(body, client),
        )
        .await
        .map_err(of_passkey_registration)?;
    Ok(Json(PasskeyRegistrationCredentialOutput { credential_id }))
}

/// The routes of the passkey registration; `S` is the application state that holds the
/// [`PasskeyRegistrationState`].
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    PasskeyRegistrationState: FromRef<S>,
{
    let router = OpenApiRouter::new()
        .routes(routes!(passkey_register_options_http))
        .routes(routes!(passkey_register_complete_http));
    super::optional_bodies(router, &["/passkeys/register/options"])
}

#[cfg(test)]
mod tests;
