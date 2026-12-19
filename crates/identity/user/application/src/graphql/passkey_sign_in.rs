//! The mutations `passkeySignInOptionsUser` and `passkeySignInCompleteUser`, their inputs and
//! their payloads.

pub mod payload;

use std::sync::Arc;

use async_graphql::{Context, Object, Value};
use shared_application::graphql::{Iterable, problem_to_error};
use shared_application::http::{ClientDetails, Problem};
use user_domain::session::ClientContext;

use super::passkey_sign_up::credential_of;
use crate::command::passkey_sign_in::{
    CompletePasskeySignIn, PasskeySignInHandler, StartPasskeySignIn,
};
use crate::http::passkey_sign_in::input::{check_complete, check_options};
use crate::problem::passkey_sign_in::of_passkey_sign_in;
pub use payload::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeySignInCompleteUserPayload,
    PasskeySignInCompleteUserPayloadData, PasskeySignInOptionsUserPayload,
    PasskeySignInOptionsUserPayloadData,
};

/// Creates WebAuthn public key request options for passkey sign-in.
#[derive(Debug)]
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeySignInOptionsUserInput {
    pub client_mutation_id: Option<String>,
    pub email: String,
    pub remember_me: Option<bool>,
}

crate::graphql::input::input_object!(PasskeySignInOptionsUserInput, "passkeySignInOptionsUserInput", "Creates WebAuthn public key request options for passkey sign-in.", { client_mutation_id: Option<String> => "clientMutationId", email: String => "email", remember_me: Option<bool> => "rememberMe" });

/// Verifies WebAuthn assertion and returns authentication data.
#[expect(
    missing_docs,
    reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
)]
pub struct PasskeySignInCompleteUserInput {
    pub client_mutation_id: Option<String>,
    pub challenge_id: String,
    pub credential: Iterable,
}

crate::graphql::input::input_object!(PasskeySignInCompleteUserInput, "passkeySignInCompleteUserInput", "Verifies WebAuthn assertion and returns authentication data.", { client_mutation_id: Option<String> => "clientMutationId", challenge_id: String => "challengeId", credential: Iterable => "credential" });

impl std::fmt::Debug for PasskeySignInCompleteUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeySignInCompleteUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

/// The mutation fields of the passkey sign-in.
#[derive(Debug, Default)]
pub struct PasskeySignInMutation;

#[Object]
impl PasskeySignInMutation {
    /// Creates WebAuthn public key request options for passkey sign-in.
    #[graphql(name = "passkeySignInOptionsUser")]
    async fn passkey_sign_in_options_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeySignInOptionsUserInput,
    ) -> async_graphql::Result<Option<PasskeySignInOptionsUserPayload>> {
        let handler = ctx.data::<Arc<PasskeySignInHandler>>()?;
        check_options(&input.email)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        let started = handler
            .start(&StartPasskeySignIn {
                email: input.email,
                remember_me: input.remember_me.unwrap_or(false),
            })
            .await
            .map_err(|error| problem_to_error(of_passkey_sign_in(error).into_problem()))?;
        Ok(Some(PasskeySignInOptionsUserPayload {
            user: Some(PasskeySignInOptionsUserPayloadData::of(
                started.challenge_id,
                Value::from_json(started.public_key).unwrap_or_default(),
            )),
            client_mutation_id: input.client_mutation_id,
        }))
    }

    /// Verifies WebAuthn assertion and returns authentication data.
    #[graphql(name = "passkeySignInCompleteUser")]
    async fn passkey_sign_in_complete_user(
        &self,
        ctx: &Context<'_>,
        input: PasskeySignInCompleteUserInput,
    ) -> async_graphql::Result<Option<PasskeySignInCompleteUserPayload>> {
        let handler = ctx.data::<Arc<PasskeySignInHandler>>()?;
        let client = ctx.data_opt::<ClientDetails>().cloned().unwrap_or_default();
        let credential = credential_of(input.credential.0);
        check_complete(&input.challenge_id, &credential)
            .map_err(|violations| problem_to_error(Problem::validation_failed(violations)))?;
        let signed_in = handler
            .complete(&CompletePasskeySignIn {
                challenge_id: input.challenge_id,
                credential,
                client: ClientContext {
                    ip_address: client.ip_address,
                    user_agent: client.user_agent,
                },
            })
            .await
            .map_err(|error| problem_to_error(of_passkey_sign_in(error).into_problem()))?;
        Ok(Some(PasskeySignInCompleteUserPayload {
            user: Some(PasskeySignInCompleteUserPayloadData::of(signed_in)),
            client_mutation_id: input.client_mutation_id,
        }))
    }
}

#[cfg(test)]
mod tests;
