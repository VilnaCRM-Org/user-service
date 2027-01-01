//! The mutations `passkeyRegistrationOptionsUser` and `passkeyRegistrationCompleteUser`, their
//! inputs and their payloads.

pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object, Value};
use shared_application::graphql::{Iterable, problem_to_error};
use shared_application::http::{ClientDetails, Problem};
use user_domain::access_token::Principal;

use crate::command::passkey_registration::{
    CompletePasskeyRegistration, PasskeyRegistrationHandler,
};
use crate::http::passkey_sign_up::input::check_complete;
use crate::problem::passkey_registration::of_passkey_registration;
pub use payload::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeyRegistrationCompleteUserPayload,
    PasskeyRegistrationCompleteUserPayloadData, PasskeyRegistrationOptionsUserPayload,
    PasskeyRegistrationOptionsUserPayloadData,
};

/// Creates WebAuthn public key creation options for the authenticated user.
#[derive(Debug)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeyRegistrationOptionsUserInput {
    pub client_mutation_id: Option<String>,
}

crate::graphql::input::input_object!(PasskeyRegistrationOptionsUserInput, "passkeyRegistrationOptionsUserInput", "Creates WebAuthn public key creation options for the authenticated user.", { client_mutation_id: Option<String> => "clientMutationId" });

/// Verifies WebAuthn attestation and stores a passkey for the authenticated user.
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeyRegistrationCompleteUserInput {
    pub client_mutation_id: Option<String>,
    pub challenge_id: String,
    pub credential: Iterable,
    pub label: Option<String>,
}

crate::graphql::input::input_object!(PasskeyRegistrationCompleteUserInput, "passkeyRegistrationCompleteUserInput", "Verifies WebAuthn attestation and stores a passkey for the authenticated user.", { client_mutation_id: Option<String> => "clientMutationId", challenge_id: String => "challengeId", credential: Iterable => "credential", label: Option<String> => "label" });

impl std::fmt::Debug for PasskeyRegistrationCompleteUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyRegistrationCompleteUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

/// The credential as a PHP `array`: a list or an object, and anything else is no credential.
fn credential_of(credential: Value) -> serde_json::Value {
    match credential {
        collection @ (Value::List(_) | Value::Object(_)) => {
            collection.into_json().unwrap_or_default()
        }
        Value::Null
        | Value::Number(_)
        | Value::String(_)
        | Value::Boolean(_)
        | Value::Enum(_)
        | Value::Binary(_) => serde_json::Value::Array(Vec::new()),
    }
}

/// The mutation fields of the passkey registration.
#[derive(Debug, Default)]
pub struct PasskeyRegistrationMutation;

#[Object]
impl PasskeyRegistrationMutation {
    /// Creates WebAuthn public key creation options for the authenticated user. Requires a confirmed account.
    #[graphql(name = "passkeyRegistrationOptionsUser")]
    async fn passkey_registration_options_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeyRegistrationOptionsUserInput,
    ) -> async_graphql::Result<Option<PasskeyRegistrationOptionsUserPayload>> {
        let handler = ctx.data::<Arc<PasskeyRegistrationHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let started = handler
            .start(ctx.data_opt::<Principal>(), &client.ip_address)
            .await
            .map_err(|error| problem_to_error(of_passkey_registration(error).into_problem()))?;
        Ok(Some(PasskeyRegistrationOptionsUserPayload {
            user: Some(PasskeyRegistrationOptionsUserPayloadData::of(
                started.challenge_id,
                json_to_value(started.public_key),
            )),
            client_mutation_id: input.client_mutation_id,
        }))
    }

    /// Verifies WebAuthn attestation and stores a passkey for the authenticated user. Requires a confirmed account.
    #[graphql(name = "passkeyRegistrationCompleteUser")]
    async fn passkey_registration_complete_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeyRegistrationCompleteUserInput,
    ) -> async_graphql::Result<Option<PasskeyRegistrationCompleteUserPayload>> {
        let handler = ctx.data::<Arc<PasskeyRegistrationHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let credential = credential_of(input.credential.0);
        let label = input.label.unwrap_or_default();
        check_complete(&input.challenge_id, &credential, &label)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        let credential_id = handler
            .complete(
                ctx.data_opt::<Principal>(),
                &CompletePasskeyRegistration {
                    challenge_id: input.challenge_id,
                    credential,
                    label,
                    client_address: client.ip_address,
                },
            )
            .await
            .map_err(|error| problem_to_error(of_passkey_registration(error).into_problem()))?;
        Ok(Some(PasskeyRegistrationCompleteUserPayload {
            user: Some(PasskeyRegistrationCompleteUserPayloadData::of(
                credential_id,
            )),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

/// A JSON value as a GraphQL value.
fn json_to_value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap_or_default()
}

#[cfg(test)]
mod tests;
