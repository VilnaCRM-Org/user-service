//! The payload of `signOutUser`: `signOutUserPayload` and the `AuthPayload` it holds
//! (`AuthPayloadFactory::createSuccessPayload`).

use async_graphql::{ID, Object, Value};
use shared_application::graphql::Iterable;

/// The IRI of the payload of a sign-out.
pub const SUCCESS_IRI: &str = "/api/auth_payloads/auth-success";
/// The identifier behind the IRI.
pub const SUCCESS_ID: &str = "auth-success";

/// What the sign-out answers with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutUserPayloadData {
    /// The IRI of the payload.
    pub id: ID,
    /// The identifier of the payload.
    pub raw_id: String,
    /// Always `true`: a failure is an error.
    pub success: bool,
}

/// SignOuts a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "signOutUserPayloadData")]
impl SignOutUserPayloadData {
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
        None
    }

    pub async fn access_token(&self) -> Option<String> {
        None
    }

    pub async fn refresh_token(&self) -> Option<String> {
        None
    }

    pub async fn pending_session_id(&self) -> Option<String> {
        None
    }

    pub async fn challenge_id(&self) -> Option<String> {
        None
    }

    pub async fn public_key(&self) -> Option<Iterable> {
        None
    }

    pub async fn credential_id(&self) -> Option<String> {
        None
    }

    pub async fn otpauth_uri(&self) -> Option<String> {
        None
    }

    pub async fn secret(&self) -> Option<String> {
        None
    }

    pub async fn recovery_codes(&self) -> Iterable {
        Iterable(Value::List(Vec::new()))
    }

    pub async fn recovery_codes_remaining(&self) -> Option<i32> {
        None
    }

    pub async fn warning(&self) -> Option<String> {
        None
    }
}

/// The payload of the mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutUserPayload {
    /// What the sign-out answers with.
    pub user: Option<SignOutUserPayloadData>,
    /// The `clientMutationId` of the input.
    pub client_mutation_id: Option<String>,
}

/// SignOuts a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "signOutUserPayload")]
impl SignOutUserPayload {
    pub async fn user(&self) -> Option<SignOutUserPayloadData> {
        self.user.clone()
    }

    pub async fn client_mutation_id(&self) -> Option<String> {
        self.client_mutation_id.clone()
    }

    /// The payload of a successful sign-out, echoing `client_mutation_id`.
    #[must_use]
    #[graphql(skip)]
    pub fn of(client_mutation_id: Option<String>) -> Self {
        Self {
            user: Some(SignOutUserPayloadData {
                id: ID::from(SUCCESS_IRI),
                raw_id: SUCCESS_ID.to_owned(),
                success: true,
            }),
            client_mutation_id,
        }
    }
}

#[cfg(test)]
mod tests;
