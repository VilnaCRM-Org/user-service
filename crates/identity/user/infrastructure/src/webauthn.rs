//! The WebAuthn adapter: `webauthn-rs-core` behind the [`PasskeyVerifier`] port, configured as
//! the PHP service configured `web-auth/webauthn-lib`.
//!
//! The options are those of the PHP `PasskeyPublicKeyOptionsFactory`: ES256 and RS256, attestation
//! `none`, a resident key and user verification required, no authenticator attachment, the
//! credentials the user has as `excludeCredentials` (registration) or `allowCredentials` (sign-in,
//! without transports, as PHP wrote the descriptors), and the configured timeout. Origins are
//! matched exactly, with no subdomains and no port leniency, as PHP configured its ceremony
//! steps. The state of a started ceremony is the JSON of the library's own state, kept next to
//! the challenge.

pub mod config;
mod cose;
pub mod php_record;

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_cbor_2::Value as Cbor;
use serde_json::Value;
use user_domain::passkey::{
    ASSERTION_REQUIRED, ATTESTATION_REQUIRED, Backup, INVALID_PAYLOAD, PasskeyChallenge,
    PasskeyError, PasskeyRecord, PasskeyVerifier, StartedCeremony,
};
use uuid::Uuid;
use webauthn_rs_core::WebauthnCore;
use webauthn_rs_core::proto::{
    AttestationConveyancePreference, AttestationFormat, AttestationMetadata, AuthenticationState,
    AuthenticatorTransport, COSEAlgorithm, Credential, ParsedAttestation, ParsedAttestationData,
    PublicKeyCredential, RegisterPublicKeyCredential, RegisteredExtensions, RegistrationState,
    UserVerificationPolicy,
};

pub use config::{ConfigurationError, PasskeyConfiguration, PasskeySettings};

/// The offset of the AAGUID in the authenticator data: the hash of the relying party id, the
/// flags and the counter come before it.
const AAGUID_OFFSET: usize = 37;
const AAGUID_END: usize = 53;

/// The ceremonies of the passkeys over `webauthn-rs-core`.
#[derive(Debug, Clone)]
pub struct WebauthnPasskeys {
    core: WebauthnCore,
    challenge_ttl: Duration,
}

impl WebauthnPasskeys {
    /// The verifier for the relying party of `configuration`.
    #[must_use]
    pub fn new(configuration: &PasskeyConfiguration) -> Self {
        Self {
            core: WebauthnCore::new_unsafe_experts_only(
                configuration.rp_name(),
                configuration.rp_id(),
                configuration.allowed_origins().to_vec(),
                configuration.timeout(),
                Some(false),
                Some(false),
            ),
            challenge_ttl: configuration.challenge_ttl(),
        }
    }
}

fn parse(credential: &str) -> Result<Value, PasskeyError> {
    serde_json::from_str(credential).map_err(|_error| PasskeyError::BadRequest(INVALID_PAYLOAD))
}

/// Whether the `response` member of `credential` has the member `name`.
fn has_response_member(credential: &Value, name: &str) -> bool {
    credential
        .get("response")
        .and_then(Value::as_object)
        .is_some_and(|response| response.contains_key(name))
}

fn decode_id(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// The credential of a stored record, as the library verifies against it. A record that does not
/// hold a usable key is a record that cannot sign in.
fn credential_of(record: &PasskeyRecord) -> Option<Credential> {
    Some(Credential {
        cred_id: decode_id(&record.credential_id)?,
        cred: cose::decode(&record.public_key)?,
        counter: record.sign_count,
        transports: None,
        user_verified: record.uv_initialized,
        backup_eligible: record.backup.eligible,
        backup_state: record.backup.status,
        registration_policy: UserVerificationPolicy::Required,
        extensions: RegisteredExtensions::none(),
        attestation: ParsedAttestation {
            data: ParsedAttestationData::None,
            metadata: AttestationMetadata::None,
        },
        attestation_format: AttestationFormat::None,
    })
}

/// The AAGUID in the authenticator data of an attestation object.
fn read_aaguid(attestation_object: &[u8]) -> Option<Uuid> {
    let Cbor::Map(object) = serde_cbor_2::from_slice(attestation_object).ok()? else {
        return None;
    };
    let Cbor::Bytes(data) = object.get(&Cbor::Text("authData".to_owned()))? else {
        return None;
    };
    Uuid::from_slice(data.get(AAGUID_OFFSET..AAGUID_END)?).ok()
}

/// The record a verified registration leaves.
fn record_of(
    credential: &Credential,
    registration: &RegisterPublicKeyCredential,
    user_handle: Vec<u8>,
) -> Option<PasskeyRecord> {
    Some(PasskeyRecord {
        credential_id: URL_SAFE_NO_PAD.encode(&credential.cred_id),
        public_key: cose::encode(&credential.cred)?,
        sign_count: credential.counter,
        transports: registration
            .response
            .transports
            .iter()
            .flatten()
            .filter(|transport| **transport != AuthenticatorTransport::Unknown)
            .map(|transport| transport.as_ref().to_owned())
            .collect(),
        aaguid: read_aaguid(&registration.response.attestation_object).unwrap_or_else(Uuid::nil),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: credential.backup_eligible,
            status: credential.backup_state,
        },
        uv_initialized: credential.user_verified,
        user_handle,
    })
}

/// Whether the user the challenge was issued for, if it names one, is the owner of `stored`.
fn user_handle_matches(challenge: &PasskeyChallenge, stored: &PasskeyRecord) -> bool {
    challenge
        .context
        .user_id
        .as_ref()
        .is_none_or(|user_id| user_id.as_bytes() == stored.user_handle.as_slice())
}

impl PasskeyVerifier for WebauthnPasskeys {
    fn challenge_ttl(&self) -> Duration {
        self.challenge_ttl
    }

    fn start_registration(
        &self,
        email: &str,
        user_id: &str,
        display_name: &str,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        let excluded = existing
            .iter()
            .map(|record| decode_id(&record.credential_id).ok_or(PasskeyError::Internal))
            .collect::<Result<Vec<_>, _>>()?;
        let builder = self
            .core
            .new_challenge_register_builder(user_id.as_bytes(), email, display_name)
            .map_err(|_error| PasskeyError::Internal)?
            .attestation(AttestationConveyancePreference::None)
            .credential_algorithms(vec![COSEAlgorithm::ES256, COSEAlgorithm::RS256])
            .require_resident_key(true)
            .authenticator_attachment(None)
            .user_verification_policy(UserVerificationPolicy::Required)
            .reject_synchronised_authenticators(false)
            .exclude_credentials(Some(excluded))
            .hints(None)
            .extensions(None);
        let generated = self.core.generate_challenge_register(builder);
        let (response, state) = generated.map_err(|_error| PasskeyError::Internal)?;
        ceremony(
            response.public_key.challenge.as_ref(),
            &response.public_key,
            &state,
        )
    }

    fn start_authentication(
        &self,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError> {
        let credentials = existing
            .iter()
            .map(|record| {
                credential_of(record)
                    .map(|credential| Credential {
                        transports: None,
                        ..credential
                    })
                    .ok_or(PasskeyError::Internal)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let started = self.core.new_challenge_authenticate_builder(
            credentials,
            Some(UserVerificationPolicy::Required),
        );
        let builder = started.map_err(|_error| PasskeyError::Internal)?;
        let builder = builder
            .extensions(None)
            .allow_backup_eligible_upgrade(true)
            .hints(None);
        let generated = self.core.generate_challenge_authenticate(builder);
        let (response, state) = generated.map_err(|_error| PasskeyError::Internal)?;
        ceremony(
            response.public_key.challenge.as_ref(),
            &response.public_key,
            &state,
        )
    }

    fn credential_id(&self, credential: &str) -> Result<String, PasskeyError> {
        let value = parse(credential)?;
        value
            .get("rawId")
            .and_then(Value::as_str)
            .and_then(decode_id)
            .map(|raw_id| URL_SAFE_NO_PAD.encode(raw_id))
            .ok_or(PasskeyError::BadRequest(INVALID_PAYLOAD))
    }

    fn verify_attestation(
        &self,
        challenge: &PasskeyChallenge,
        credential: &str,
    ) -> Result<PasskeyRecord, PasskeyError> {
        let value = parse(credential)?;
        if !has_response_member(&value, "attestationObject") {
            return Err(PasskeyError::BadRequest(
                if has_response_member(&value, "authenticatorData") {
                    ATTESTATION_REQUIRED
                } else {
                    INVALID_PAYLOAD
                },
            ));
        }
        let registration: RegisterPublicKeyCredential = serde_json::from_value(value)
            .map_err(|_error| PasskeyError::BadRequest(INVALID_PAYLOAD))?;
        let state: RegistrationState =
            serde_json::from_str(&challenge.state).map_err(|_error| PasskeyError::Rejected)?;
        let verified = self
            .core
            .register_credential(&registration, &state, None)
            .map_err(|_error| PasskeyError::Rejected)?;
        let user_handle = challenge
            .context
            .user_id
            .as_deref()
            .map_or_default(|user_id| user_id.as_bytes().to_vec());
        record_of(&verified, &registration, user_handle).ok_or(PasskeyError::Rejected)
    }

    fn verify_assertion(
        &self,
        challenge: &PasskeyChallenge,
        credential: &str,
        stored: &PasskeyRecord,
    ) -> Result<PasskeyRecord, PasskeyError> {
        let value = parse(credential)?;
        if !has_response_member(&value, "authenticatorData") {
            return Err(PasskeyError::BadRequest(
                if has_response_member(&value, "attestationObject") {
                    ASSERTION_REQUIRED
                } else {
                    INVALID_PAYLOAD
                },
            ));
        }
        let assertion: PublicKeyCredential = serde_json::from_value(value)
            .map_err(|_error| PasskeyError::BadRequest(INVALID_PAYLOAD))?;
        let state: AuthenticationState =
            serde_json::from_str(&challenge.state).map_err(|_error| PasskeyError::Rejected)?;
        let known = credential_of(stored).ok_or(PasskeyError::Rejected)?;
        let handle_matches = user_handle_matches(challenge, stored)
            && assertion
                .response
                .user_handle
                .as_ref()
                .is_none_or(|handle| *handle == stored.user_handle);
        if !handle_matches {
            return Err(PasskeyError::Rejected);
        }
        let result = self
            .core
            .authenticate_single_credential(&assertion, &state, &known)
            .map_err(|_error| PasskeyError::Rejected)?;
        Ok(PasskeyRecord {
            sign_count: result.counter(),
            backup: Backup {
                eligible: result.backup_eligible(),
                status: result.backup_state(),
            },
            ..stored.clone()
        })
    }
}

/// The challenge, the options and the state of a started ceremony, as the port gives them.
fn ceremony(
    challenge: &[u8],
    options: &impl serde::Serialize,
    state: &impl serde::Serialize,
) -> Result<StartedCeremony, PasskeyError> {
    Ok(StartedCeremony {
        challenge: URL_SAFE_NO_PAD.encode(challenge),
        options: serde_json::to_string(options).map_err(|_error| PasskeyError::Internal)?,
        state: serde_json::to_string(state).map_err(|_error| PasskeyError::Internal)?,
    })
}

#[cfg(test)]
mod tests;
