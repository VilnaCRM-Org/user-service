//! The payload of `signInUser`: `signInUserPayload` and the `AuthPayload` it holds.

use async_graphql::{ID, Object, Value};
use shared_application::graphql::Iterable;

use crate::command::sign_in::SignedIn;

/// The IRI of the payload of a sign-in (`AuthPayloadFactory::createFromSignInResponse`).
pub const SIGN_IN_IRI: &str = "/api/auth_payloads/auth-sign-in";
/// The identifier behind the IRI.
pub const SIGN_IN_ID: &str = "auth-sign-in";

/// What the sign-in answers with.
#[derive(Clone, PartialEq, Eq)]
pub struct SignInUserPayloadData {
    /// The IRI of the payload.
    pub id: ID,
    /// The identifier of the payload.
    pub raw_id: String,
    /// Always `true`: a failure is an error.
    pub success: bool,
    /// Whether a second factor is still due.
    pub two_factor_enabled: Option<bool>,
    /// The access token.
    pub access_token: Option<String>,
    /// The refresh token.
    pub refresh_token: Option<String>,
    /// The identifier of the step that waits for the second factor.
    pub pending_session_id: Option<String>,
    /// Not used by the sign-in.
    pub challenge_id: Option<String>,
    /// Not used by the sign-in.
    pub public_key: Option<Iterable>,
    /// Not used by the sign-in.
    pub credential_id: Option<String>,
    /// Not used by the sign-in.
    pub otpauth_uri: Option<String>,
    /// Not used by the sign-in.
    pub secret: Option<String>,
    /// Always empty for the sign-in.
    pub recovery_codes: Iterable,
    /// Not used by the sign-in.
    pub recovery_codes_remaining: Option<i32>,
    /// Not used by the sign-in.
    pub warning: Option<String>,
}

/// SignIns a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "signInUserPayloadData")]
impl SignInUserPayloadData {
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

    /// The payload of a sign-in that ended as `signed_in`.
    #[must_use]
    #[graphql(skip)]
    pub fn of(signed_in: &SignedIn) -> Self {
        let (two_factor_enabled, access_token, refresh_token, pending_session_id) = match signed_in
        {
            SignedIn::Tokens(tokens) => (
                false,
                Some(tokens.access_token.clone()),
                Some(tokens.refresh_token.clone()),
                None,
            ),
            SignedIn::TwoFactorPending { pending_session_id } => {
                (true, None, None, Some(pending_session_id.clone()))
            }
        };
        Self {
            id: ID::from(SIGN_IN_IRI),
            raw_id: SIGN_IN_ID.to_owned(),
            success: true,
            two_factor_enabled: Some(two_factor_enabled),
            access_token,
            refresh_token,
            pending_session_id,
            challenge_id: None,
            public_key: None,
            credential_id: None,
            otpauth_uri: None,
            secret: None,
            recovery_codes: Iterable(Value::List(Vec::new())),
            recovery_codes_remaining: None,
            warning: None,
        }
    }
}

/// SignIns a AuthPayload.
#[expect(
    clippy::doc_markdown,
    reason = "the description is the one of the contract snapshot, verbatim"
)]
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object(name = "signInUserPayload")]
impl SignInUserPayload {
    pub async fn user(&self) -> Option<SignInUserPayloadData> {
        self.user.clone()
    }

    pub async fn client_mutation_id(&self) -> Option<String> {
        self.client_mutation_id.clone()
    }

    /// The payload of a sign-in that ended as `signed_in`, echoing `client_mutation_id`.
    #[must_use]
    #[graphql(skip)]
    pub fn of(signed_in: &SignedIn, client_mutation_id: Option<String>) -> Self {
        Self {
            user: Some(SignInUserPayloadData::of(signed_in)),
            client_mutation_id,
        }
    }
}

impl std::fmt::Debug for SignInUserPayloadData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInUserPayloadData")
            .field("id", &self.id)
            .field("two_factor_enabled", &self.two_factor_enabled)
            .finish_non_exhaustive()
    }
}

/// The payload of the mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInUserPayload {
    /// What the sign-in answers with.
    pub user: Option<SignInUserPayloadData>,
    /// The `clientMutationId` of the input.
    pub client_mutation_id: Option<String>,
}

#[cfg(test)]
mod tests;
