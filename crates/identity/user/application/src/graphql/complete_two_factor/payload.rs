//! The payload of `completeTwoFactorUser`: `completeTwoFactorUserPayload` and the `AuthPayload` it holds.

use async_graphql::{ID, Object, Value};
use shared_application::graphql::Iterable;

use crate::command::complete_two_factor::Completed;

/// The IRI of the payload of a completed sign-in (`AuthPayloadFactory::createFromCompleteTwoFactorResponse`).
pub const COMPLETE_TWO_FACTOR_IRI: &str = "/api/auth_payloads/auth-complete-two-factor";
/// The identifier behind the IRI.
pub const COMPLETE_TWO_FACTOR_ID: &str = "auth-complete-two-factor";

/// What the completion answers with.
#[derive(Clone, PartialEq, Eq)]
pub struct CompleteTwoFactorUserPayloadData {
    /// The IRI of the payload.
    pub id: ID,
    /// The identifier of the payload.
    pub raw_id: String,
    /// Always `true`: a failure is an error.
    pub success: bool,
    /// Not used by the completion.
    pub two_factor_enabled: Option<bool>,
    /// The access token.
    pub access_token: Option<String>,
    /// The refresh token.
    pub refresh_token: Option<String>,
    /// Not used by the completion.
    pub pending_session_id: Option<String>,
    /// Not used by the completion.
    pub challenge_id: Option<String>,
    /// Not used by the completion.
    pub public_key: Option<Iterable>,
    /// Not used by the completion.
    pub credential_id: Option<String>,
    /// Not used by the completion.
    pub otpauth_uri: Option<String>,
    /// Not used by the completion.
    pub secret: Option<String>,
    /// Always empty for the completion.
    pub recovery_codes: Iterable,
    /// Not used by the completion.
    pub recovery_codes_remaining: Option<i32>,
    /// Not used by the completion.
    pub warning: Option<String>,
}

/// CompleteTwoFactors a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "completeTwoFactorUserPayloadData")]
impl CompleteTwoFactorUserPayloadData {
    pub async fn id(&self) -> ID {
        self.id.clone()
    }

    #[graphql(name = "_id")]
    pub async fn raw_id(&self) -> String {
        self.raw_id.clone()
    }

    pub async fn success(&self) -> bool {
        self.success
    }

    pub async fn two_factor_enabled(&self) -> Option<bool> {
        self.two_factor_enabled
    }

    pub async fn access_token(&self) -> Option<String> {
        self.access_token.clone()
    }

    pub async fn refresh_token(&self) -> Option<String> {
        self.refresh_token.clone()
    }

    pub async fn pending_session_id(&self) -> Option<String> {
        self.pending_session_id.clone()
    }

    pub async fn challenge_id(&self) -> Option<String> {
        self.challenge_id.clone()
    }

    pub async fn public_key(&self) -> Option<Iterable> {
        self.public_key.clone()
    }

    pub async fn credential_id(&self) -> Option<String> {
        self.credential_id.clone()
    }

    pub async fn otpauth_uri(&self) -> Option<String> {
        self.otpauth_uri.clone()
    }

    pub async fn secret(&self) -> Option<String> {
        self.secret.clone()
    }

    pub async fn recovery_codes(&self) -> Iterable {
        self.recovery_codes.clone()
    }

    pub async fn recovery_codes_remaining(&self) -> Option<i32> {
        self.recovery_codes_remaining
    }

    pub async fn warning(&self) -> Option<String> {
        self.warning.clone()
    }

    /// The payload of a sign-in that ended as `completed`.
    #[must_use]
    #[graphql(skip)]
    pub fn of(completed: &Completed) -> Self {
        Self {
            id: ID::from(COMPLETE_TWO_FACTOR_IRI),
            raw_id: COMPLETE_TWO_FACTOR_ID.to_owned(),
            success: true,
            two_factor_enabled: Some(true),
            access_token: Some(completed.tokens.access_token.clone()),
            refresh_token: Some(completed.tokens.refresh_token.clone()),
            pending_session_id: None,
            challenge_id: None,
            public_key: None,
            credential_id: None,
            otpauth_uri: None,
            secret: None,
            recovery_codes: Iterable(Value::List(Vec::new())),
            recovery_codes_remaining: completed
                .recovery_codes_remaining
                .map(|remaining| i32::try_from(remaining).unwrap_or(i32::MAX)),
            warning: completed.warning.clone(),
        }
    }
}

/// CompleteTwoFactors a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "completeTwoFactorUserPayload")]
impl CompleteTwoFactorUserPayload {
    pub async fn user(&self) -> Option<CompleteTwoFactorUserPayloadData> {
        self.user.clone()
    }

    pub async fn client_mutation_id(&self) -> Option<String> {
        self.client_mutation_id.clone()
    }

    /// The payload of a sign-in that ended as `completed`, echoing `client_mutation_id`.
    #[must_use]
    #[graphql(skip)]
    pub fn of(completed: &Completed, client_mutation_id: Option<String>) -> Self {
        Self {
            user: Some(CompleteTwoFactorUserPayloadData::of(completed)),
            client_mutation_id,
        }
    }
}

impl std::fmt::Debug for CompleteTwoFactorUserPayloadData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompleteTwoFactorUserPayloadData")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The payload of the mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteTwoFactorUserPayload {
    /// What the completion answers with.
    pub user: Option<CompleteTwoFactorUserPayloadData>,
    /// The `clientMutationId` of the input.
    pub client_mutation_id: Option<String>,
}

#[cfg(test)]
mod tests;
