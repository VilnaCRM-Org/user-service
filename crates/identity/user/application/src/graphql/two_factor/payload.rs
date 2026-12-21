//! The payloads of the four two-factor mutations: the same `AuthPayload` fields under four names.

use async_graphql::{ID, Value};
use shared_application::graphql::Iterable;
use user_domain::two_factor::TotpSetup;

/// The IRI prefix of every `AuthPayload`.
const IRI_PREFIX: &str = "/api/auth_payloads/";

/// The values of an `AuthPayload` that a two-factor mutation fills; the rest is `null`.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthFields {
    /// The identifier of the payload (`auth-setup-two-factor`, …).
    pub raw_id: &'static str,
    /// The provisioning URI of a setup.
    pub otpauth_uri: Option<String>,
    /// The secret of a setup.
    pub secret: Option<String>,
    /// The recovery codes of a confirmation or a regeneration.
    pub recovery_codes: Vec<String>,
}

impl std::fmt::Debug for AuthFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthFields")
            .field("raw_id", &self.raw_id)
            .finish_non_exhaustive()
    }
}

impl AuthFields {
    /// `AuthPayloadFactory::createFromSetupTwoFactorResponse`.
    #[must_use]
    pub fn of_setup(setup: TotpSetup) -> Self {
        Self {
            raw_id: "auth-setup-two-factor",
            otpauth_uri: Some(setup.otpauth_uri),
            secret: Some(setup.secret),
            recovery_codes: Vec::new(),
        }
    }

    /// `AuthPayloadFactory::createFromConfirmTwoFactorResponse`.
    #[must_use]
    pub const fn of_confirmation(recovery_codes: Vec<String>) -> Self {
        Self {
            raw_id: "auth-confirm-two-factor",
            otpauth_uri: None,
            secret: None,
            recovery_codes,
        }
    }

    /// `AuthPayloadFactory::createSuccessPayload`.
    #[must_use]
    pub const fn success() -> Self {
        Self {
            raw_id: "auth-success",
            otpauth_uri: None,
            secret: None,
            recovery_codes: Vec::new(),
        }
    }

    /// `AuthPayloadFactory::createFromRegenerateRecoveryCodesResponse`.
    #[must_use]
    pub const fn of_regeneration(recovery_codes: Vec<String>) -> Self {
        Self {
            raw_id: "auth-regenerate-recovery-codes",
            otpauth_uri: None,
            secret: None,
            recovery_codes,
        }
    }

    /// The IRI of the payload.
    #[must_use]
    pub fn iri(&self) -> ID {
        ID::from(format!("{IRI_PREFIX}{}", self.raw_id))
    }

    /// The recovery codes as the `Iterable` scalar: a list of strings.
    #[must_use]
    pub fn codes(&self) -> Iterable {
        Iterable(Value::List(
            self.recovery_codes
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ))
    }
}

/// One payload: the object of the data under the name of the mutation, and the payload that holds
/// it with the echoed `clientMutationId`.
macro_rules! payload {
    ($data:ident, $data_name:literal, $payload:ident, $payload_name:literal, $description:literal) => {
        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $data(pub AuthFields);

        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[expect(
            missing_docs,
            reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
        )]
        #[expect(
            clippy::missing_errors_doc,
            reason = "the expansion of the object macro makes every resolver return a `Result`"
        )]
        #[::async_graphql::Object(name = $data_name)]
        impl $data {
            pub async fn id(&self) -> ::async_graphql::ID {
                self.0.iri()
            }

            #[graphql(name = "_id")]
            pub async fn raw_id(&self) -> String {
                self.0.raw_id.to_owned()
            }

            pub async fn success(&self) -> bool {
                true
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

            pub async fn public_key(&self) -> Option<::shared_application::graphql::Iterable> {
                None
            }

            pub async fn credential_id(&self) -> Option<String> {
                None
            }

            pub async fn otpauth_uri(&self) -> Option<String> {
                self.0.otpauth_uri.clone()
            }

            pub async fn secret(&self) -> Option<String> {
                self.0.secret.clone()
            }

            pub async fn recovery_codes(&self) -> ::shared_application::graphql::Iterable {
                self.0.codes()
            }

            pub async fn recovery_codes_remaining(&self) -> Option<i32> {
                None
            }

            pub async fn warning(&self) -> Option<String> {
                None
            }
        }

        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $payload {
            /// What the mutation answers with.
            pub user: Option<$data>,
            /// The `clientMutationId` of the input.
            pub client_mutation_id: Option<String>,
        }

        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[expect(
            missing_docs,
            reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
        )]
        #[expect(
            clippy::missing_errors_doc,
            reason = "the expansion of the object macro makes every resolver return a `Result`"
        )]
        #[::async_graphql::Object(name = $payload_name)]
        impl $payload {
            pub async fn user(&self) -> Option<$data> {
                self.user.clone()
            }

            pub async fn client_mutation_id(&self) -> Option<String> {
                self.client_mutation_id.clone()
            }

            /// The payload of `fields`, echoing `client_mutation_id`.
            #[must_use]
            #[graphql(skip)]
            pub const fn of(fields: AuthFields, client_mutation_id: Option<String>) -> Self {
                Self {
                    user: Some($data(fields)),
                    client_mutation_id,
                }
            }
        }
    };
}

pub(crate) use payload;

payload!(
    SetupTwoFactorUserPayloadData,
    "setupTwoFactorUserPayloadData",
    SetupTwoFactorUserPayload,
    "setupTwoFactorUserPayload",
    "SetupTwoFactors a AuthPayload."
);
payload!(
    ConfirmTwoFactorUserPayloadData,
    "confirmTwoFactorUserPayloadData",
    ConfirmTwoFactorUserPayload,
    "confirmTwoFactorUserPayload",
    "ConfirmTwoFactors a AuthPayload."
);
payload!(
    DisableTwoFactorUserPayloadData,
    "disableTwoFactorUserPayloadData",
    DisableTwoFactorUserPayload,
    "disableTwoFactorUserPayload",
    "DisableTwoFactors a AuthPayload."
);
payload!(
    RegenerateRecoveryCodesUserPayloadData,
    "regenerateRecoveryCodesUserPayloadData",
    RegenerateRecoveryCodesUserPayload,
    "regenerateRecoveryCodesUserPayload",
    "RegenerateRecoveryCodess a AuthPayload."
);

#[cfg(test)]
mod tests;
