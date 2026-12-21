//! The payloads of `passkeySignInOptionsUser` and `passkeySignInCompleteUser`, and the
//! `AuthPayload` each holds.

use async_graphql::{ID, Object, SimpleObject, Value};
use shared_application::graphql::Iterable;

use crate::command::passkey_sign_in::PasskeySignedIn;
use crate::graphql::passkey_sign_up::payload::{empty_list, step};

/// The IRI of the payload of the first step (`createFromPasskeyOptionsResponse`).
pub const OPTIONS_IRI: &str = "/api/auth_payloads/auth-passkey-signin-options";
/// The identifier behind the IRI of the first step.
pub const OPTIONS_ID: &str = "auth-passkey-signin-options";
/// The IRI of the payload of the second step (`createFromPasskeyAuthenticationResult`).
pub const COMPLETE_IRI: &str = "/api/auth_payloads/auth-passkey-signin-complete";
/// The identifier behind the IRI of the second step.
pub const COMPLETE_ID: &str = "auth-passkey-signin-complete";

step!(
    PasskeySignInOptionsUserPayloadData,
    "passkeySignInOptionsUserPayloadData",
    PasskeySignInOptionsUserPayload,
    "passkeySignInOptionsUserPayload",
    "Creates WebAuthn public key request options for passkey sign-in."
);

step!(
    PasskeySignInCompleteUserPayloadData,
    "passkeySignInCompleteUserPayloadData",
    PasskeySignInCompleteUserPayload,
    "passkeySignInCompleteUserPayload",
    "Verifies WebAuthn assertion and returns authentication data."
);

impl PasskeySignInOptionsUserPayloadData {
    /// The payload of a started sign-in (`AuthPayloadFactory::createFromPasskeyOptionsResponse`).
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

impl PasskeySignInCompleteUserPayloadData {
    /// The payload of a completed sign-in
    /// (`AuthPayloadFactory::createFromPasskeyAuthenticationResult`): the tokens, or the pending
    /// step of the second factor and no tokens.
    #[must_use]
    pub fn of(signed_in: PasskeySignedIn) -> Self {
        let (two_factor_enabled, access_token, refresh_token, pending_session_id) = match signed_in
        {
            PasskeySignedIn::Tokens { tokens, .. } => (
                false,
                Some(tokens.access_token),
                Some(tokens.refresh_token),
                None,
            ),
            PasskeySignedIn::TwoFactorPending { pending_session_id } => {
                (true, None, None, Some(pending_session_id))
            }
        };
        Self {
            id: ID::from(COMPLETE_IRI),
            raw_id: COMPLETE_ID.to_owned(),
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
            recovery_codes: empty_list(),
            recovery_codes_remaining: None,
            warning: None,
        }
    }
}
