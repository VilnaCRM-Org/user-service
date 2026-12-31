//! The mutations `passkeySignUpOptionsUser` and `passkeySignUpCompleteUser`, their inputs and
//! their payloads.

pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object, Value};
use shared_application::graphql::{Iterable, problem_to_error, request_locale};
use shared_application::http::{ClientDetails, Problem};
use user_domain::session::ClientContext;

use crate::command::passkey_sign_up::{
    CompletePasskeySignUp, PasskeySignUpHandler, StartPasskeySignUp,
};
use crate::http::passkey_sign_up::input::{check_complete, check_options};
use crate::problem::passkey_sign_up::of_passkey_sign_up;
pub use payload::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeySignUpCompleteUserPayload,
    PasskeySignUpCompleteUserPayloadData, PasskeySignUpOptionsUserPayload,
    PasskeySignUpOptionsUserPayloadData,
};

/// Creates WebAuthn public key creation options for a new passkey-backed account.
#[derive(Debug)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeySignUpOptionsUserInput {
    pub client_mutation_id: Option<String>,
    pub email: String,
    pub initials: String,
    pub display_name: Option<String>,
}

crate::graphql::input::input_object!(PasskeySignUpOptionsUserInput, "passkeySignUpOptionsUserInput", "Creates WebAuthn public key creation options for a new passkey-backed account.", { client_mutation_id: Option<String> => "clientMutationId", email: String => "email", initials: String => "initials", display_name: Option<String> => "displayName" });

/// Verifies WebAuthn attestation, creates the account, stores the passkey, and returns authentication data.
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeySignUpCompleteUserInput {
    pub client_mutation_id: Option<String>,
    pub challenge_id: String,
    pub credential: Iterable,
    pub label: Option<String>,
    pub remember_me: Option<bool>,
}

crate::graphql::input::input_object!(PasskeySignUpCompleteUserInput, "passkeySignUpCompleteUserInput", "Verifies WebAuthn attestation, creates the account, stores the passkey, and returns authentication data.", { client_mutation_id: Option<String> => "clientMutationId", challenge_id: String => "challengeId", credential: Iterable => "credential", label: Option<String> => "label", remember_me: Option<bool> => "rememberMe" });

impl std::fmt::Debug for PasskeySignUpCompleteUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeySignUpCompleteUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

/// The credential as a PHP `array`: a list or an object, and anything else is no credential.
pub(crate) fn credential_of(credential: Value) -> serde_json::Value {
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

/// The mutation fields of the passkey sign-up.
#[derive(Debug, Default)]
pub struct PasskeySignUpMutation;

#[Object]
impl PasskeySignUpMutation {
    /// Creates WebAuthn public key creation options for a new passkey-backed account.
    #[graphql(name = "passkeySignUpOptionsUser")]
    async fn passkey_sign_up_options_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeySignUpOptionsUserInput,
    ) -> async_graphql::Result<Option<PasskeySignUpOptionsUserPayload>> {
        let handler = ctx.data::<Arc<PasskeySignUpHandler>>()?;
        let display_name = input.display_name.unwrap_or_default();
        check_options(&input.email, &input.initials, &display_name)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        let started = handler
            .start(&StartPasskeySignUp {
                email: input.email,
                initials: input.initials,
                display_name,
            })
            .await
            .map_err(|error| problem_to_error(of_passkey_sign_up(error).into_problem()))?;
        Ok(Some(PasskeySignUpOptionsUserPayload {
            user: Some(PasskeySignUpOptionsUserPayloadData::of(
                started.challenge_id,
                json_to_value(started.public_key),
            )),
            client_mutation_id: input.client_mutation_id,
        }))
    }

    /// Verifies WebAuthn attestation, creates the account, stores the passkey, and returns authentication data.
    #[graphql(name = "passkeySignUpCompleteUser")]
    async fn passkey_sign_up_complete_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeySignUpCompleteUserInput,
    ) -> async_graphql::Result<Option<PasskeySignUpCompleteUserPayload>> {
        let handler = ctx.data::<Arc<PasskeySignUpHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let credential = credential_of(input.credential.0);
        let label = input.label.unwrap_or_default();
        check_complete(&input.challenge_id, &credential, &label)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        let tokens = handler
            .complete(&CompletePasskeySignUp {
                challenge_id: input.challenge_id,
                credential,
                label,
                remember_me: input.remember_me.unwrap_or(false),
                client: ClientContext {
                    ip_address: client.ip_address,
                    user_agent: client.user_agent,
                },
                locale: request_locale(ctx),
            })
            .await
            .map_err(|error| problem_to_error(of_passkey_sign_up(error).into_problem()))?;
        Ok(Some(PasskeySignUpCompleteUserPayload {
            user: Some(PasskeySignUpCompleteUserPayloadData::of(
                tokens.access_token,
                tokens.refresh_token,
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
