//! The payloads of `passkeySignUpOptionsUser` and `passkeySignUpCompleteUser`, and the
//! `AuthPayload` each holds.

use async_graphql::{ID, Object, SimpleObject, Value};
use shared_application::graphql::Iterable;

/// The IRI of the payload of the first step (`createFromPasskeyOptionsResponse`).
pub const OPTIONS_IRI: &str = "/api/auth_payloads/auth-passkey-signup-options";
/// The identifier behind the IRI of the first step.
pub const OPTIONS_ID: &str = "auth-passkey-signup-options";
/// The IRI of the payload of the second step (`createFromPasskeyAuthenticationResult`).
pub const COMPLETE_IRI: &str = "/api/auth_payloads/auth-passkey-signup-complete";
/// The identifier behind the IRI of the second step.
pub const COMPLETE_ID: &str = "auth-passkey-signup-complete";

pub(crate) const fn empty_list() -> Iterable {
    Iterable(Value::List(Vec::new()))
}

/// One payload step: the `AuthPayload` type, a `Node` that the schema lists, and the payload
/// that holds it.
macro_rules! step {
    ($data:ident, $data_name:literal, $payload:ident, $payload_name:literal, $description:literal) => {
        #[doc = $description]
        #[derive(Clone, PartialEq, Eq)]
        pub struct $data {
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
            /// The identifier of the challenge.
            pub challenge_id: Option<String>,
            /// The WebAuthn options.
            pub public_key: Option<Iterable>,
            /// Not used by the passkey sign-up.
            pub credential_id: Option<String>,
            /// Not used by the passkey sign-up.
            pub otpauth_uri: Option<String>,
            /// Not used by the passkey sign-up.
            pub secret: Option<String>,
            /// Always empty for the passkey sign-up.
            pub recovery_codes: Iterable,
            /// Not used by the passkey sign-up.
            pub recovery_codes_remaining: Option<i32>,
            /// Not used by the passkey sign-up.
            pub warning: Option<String>,
        }

        #[doc = $description]
        #[expect(
            missing_docs,
            reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
        )]
        #[expect(
            clippy::missing_errors_doc,
            reason = "the resolvers cannot fail: the Result belongs to the expansion of the macro"
        )]
        #[Object(name = $data_name)]
        impl $data {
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
        }

        impl std::fmt::Debug for $data {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct($data_name)
                    .field("id", &self.id)
                    .finish_non_exhaustive()
            }
        }

        #[doc = $description]
        #[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
        #[graphql(name = $payload_name)]
        #[expect(
            missing_docs,
            reason = "the fields stay without doc comments: the contract snapshot has no descriptions for them"
        )]
        pub struct $payload {
            pub user: Option<$data>,
            pub client_mutation_id: Option<String>,
        }
    };
}

pub(crate) use step;

step!(
    PasskeySignUpOptionsUserPayloadData,
    "passkeySignUpOptionsUserPayloadData",
    PasskeySignUpOptionsUserPayload,
    "passkeySignUpOptionsUserPayload",
    "Creates WebAuthn public key creation options for a new passkey-backed account."
);

step!(
    PasskeySignUpCompleteUserPayloadData,
    "passkeySignUpCompleteUserPayloadData",
    PasskeySignUpCompleteUserPayload,
    "passkeySignUpCompleteUserPayload",
    "Verifies WebAuthn attestation, creates the account, stores the passkey, and returns authentication data."
);

impl PasskeySignUpOptionsUserPayloadData {
    /// The payload of a started sign-up (`AuthPayloadFactory::createFromPasskeyOptionsResponse`).
    #[must_use]
    pub fn of(challenge_id: String, public_key: Value) -> Self {
        Self {
            id: ID::from(OPTIONS_IRI),
            raw_id: OPTIONS_ID.to_owned(),
            success: true,
            two_factor_enabled: None,
            access_token: None,
            refresh_token: None,
            pending_session_id: None,
            challenge_id: Some(challenge_id),
            public_key: Some(Iterable(public_key)),
            credential_id: None,
            otpauth_uri: None,
            secret: None,
            recovery_codes: empty_list(),
            recovery_codes_remaining: None,
            warning: None,
        }
    }
}

impl PasskeySignUpCompleteUserPayloadData {
    /// The payload of a completed sign-up
    /// (`AuthPayloadFactory::createFromPasskeyAuthenticationResult`): no second factor is due.
    #[must_use]
    pub fn of(access_token: String, refresh_token: String) -> Self {
        Self {
            id: ID::from(COMPLETE_IRI),
            raw_id: COMPLETE_ID.to_owned(),
            success: true,
            two_factor_enabled: Some(false),
            access_token: Some(access_token),
            refresh_token: Some(refresh_token),
            pending_session_id: None,
            challenge_id: None,
            public_key: None,
            credential_id: None,
            otpauth_uri: None,
            secret: None,
            recovery_codes: empty_list(),
            recovery_codes_remaining: None,
            warning: None,
        }
    }
}
