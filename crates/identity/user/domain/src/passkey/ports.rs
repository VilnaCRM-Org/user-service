//! The ports of the passkeys: the two stores and the verifier of the ceremonies.

use std::time::{Duration, SystemTime};

use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Classified, ErrorClass};

use super::challenge::{PasskeyChallenge, PasskeyPurpose};
use super::credential::{PasskeyCredential, PasskeyRecord, PasskeyUsage};

/// A store could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the passkey store is unavailable")]
pub struct PasskeyStoreError;

impl Classified for PasskeyStoreError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Transient
    }
}

/// The event of a registration could not be built or stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the passkey event could not be stored")]
pub struct PasskeyEventsFailed;

/// Appends an event of a passkey to the outbox, from where the relay publishes it.
#[async_trait::async_trait]
pub trait PasskeyEventSink: std::fmt::Debug + Send + Sync {
    /// Stores `message` for the relay.
    ///
    /// # Errors
    ///
    /// [`PasskeyEventsFailed`] when the outbox cannot be written.
    async fn append(&self, message: OutboxMessage) -> Result<(), PasskeyEventsFailed>;
}

/// Stores the challenges of the ceremonies.
#[async_trait::async_trait]
pub trait PasskeyChallengeStore: std::fmt::Debug + Send + Sync {
    /// Stores `challenge`.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn save(&self, challenge: &PasskeyChallenge) -> Result<(), PasskeyStoreError>;

    /// The challenge `id`, claimed or not, expired or not.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn find_by_id(&self, id: &str) -> Result<Option<PasskeyChallenge>, PasskeyStoreError>;

    /// Claims the challenge `id` of `purpose` at `now` and returns it, unless it is claimed
    /// already, expired (at or after its expiry) or of another purpose. Of any number of
    /// parallel claims, at most one wins.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn claim_active(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError>;

    /// [`claim_active`](Self::claim_active) for a challenge that was issued for `user_id`.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn claim_active_for_user(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        user_id: &str,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError>;

    /// Deletes the challenge `id`; answers whether there was one.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError>;

    /// Deletes every challenge that is expired at `now`, claimed or not (the replacement of the
    /// TTL index of the PHP service); answers how many.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn purge_expired(&self, now: SystemTime) -> Result<u64, PasskeyStoreError>;
}

/// What a guarded save did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardedSave {
    /// The credential is stored.
    Stored,
    /// A credential with the same credential id is stored already; nothing was written.
    Taken,
    /// The password of the account changed, or the account is gone; nothing was written.
    PasswordChanged,
}

/// Stores the credentials of the users.
#[async_trait::async_trait]
pub trait PasskeyCredentialStore: std::fmt::Debug + Send + Sync {
    /// Stores a new credential; answers `false`, and stores nothing, when a credential with the
    /// same credential id is stored already (the unique index decides a race between two
    /// registrations of one authenticator).
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn save(&self, credential: &PasskeyCredential) -> Result<bool, PasskeyStoreError>;

    /// Stores a new credential only while the password of its account is still
    /// `expected_password_hash`, in one transaction that keeps a change of the password waiting,
    /// so that a registration cannot outlive a reset that ran beside it.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn save_if_password(
        &self,
        credential: &PasskeyCredential,
        expected_password_hash: &str,
    ) -> Result<GuardedSave, PasskeyStoreError>;

    /// Writes `credential` (its record and its time of use) only when the stored credential
    /// still has the usage `expected`; answers whether it did, so that two sign-ins that started
    /// from the same counter cannot both advance it and the counter never rolls back.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn record_usage(
        &self,
        credential: &PasskeyCredential,
        expected: PasskeyUsage,
    ) -> Result<bool, PasskeyStoreError>;

    /// Deletes the credential `id`; answers whether there was one.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError>;

    /// Deletes every credential of `user_id`; answers how many.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn delete_by_user_id(&self, user_id: &str) -> Result<u64, PasskeyStoreError>;

    /// The credential with the credential id `credential_id`.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn find_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<Option<PasskeyCredential>, PasskeyStoreError>;

    /// The credentials of `user_id`, oldest first.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn find_by_user_id(
        &self,
        user_id: &str,
    ) -> Result<Vec<PasskeyCredential>, PasskeyStoreError>;

    /// Whether a credential with the credential id `credential_id` exists.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    async fn exists_by_credential_id(&self, credential_id: &str)
    -> Result<bool, PasskeyStoreError>;
}

/// Why a ceremony could not be started or verified.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PasskeyError {
    /// The payload is not a well-formed credential, or is of the wrong kind: a `400` with this
    /// detail, as PHP answered.
    #[error("{0}")]
    BadRequest(&'static str),
    /// The credential did not verify: a `401` with `Invalid passkey credential.`.
    #[error("Invalid passkey credential.")]
    Rejected,
    /// The ceremony could not be built, which is a fault of the service.
    #[error("the passkey ceremony could not be built")]
    Internal,
}

/// The detail of a payload that is not a credential.
pub const INVALID_PAYLOAD: &str = "Invalid passkey credential payload.";
/// The detail of a sign-up or registration answered with an assertion.
pub const ATTESTATION_REQUIRED: &str = "Passkey attestation response is required.";
/// The detail of a sign-in answered with an attestation.
pub const ASSERTION_REQUIRED: &str = "Passkey assertion response is required.";

impl Classified for PasskeyError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::BadRequest(_) => ErrorClass::Validation,
            Self::Rejected => ErrorClass::Unauthenticated,
            Self::Internal => ErrorClass::Internal,
        }
    }
}

/// A ceremony that was started: what the client gets and what the server keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedCeremony {
    /// The challenge bytes, in unpadded base64url.
    pub challenge: String,
    /// The `publicKey` options for the client, as JSON.
    pub options: String,
    /// The state of the ceremony, as JSON, for the verifier to finish it.
    pub state: String,
}

/// Starts and verifies the WebAuthn ceremonies.
///
/// A credential arrives as the JSON the browser produced (`PublicKeyCredential` as JSON).
pub trait PasskeyVerifier: std::fmt::Debug + Send + Sync {
    /// How long a challenge stays valid.
    fn challenge_ttl(&self) -> Duration;

    /// Starts the registration of a credential of the user `user_id`, who signs in as `email`
    /// and is shown as `display_name`; the credentials in `existing` are excluded.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Internal`] when the options cannot be built.
    fn start_registration(
        &self,
        email: &str,
        user_id: &str,
        display_name: &str,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError>;

    /// Starts a sign-in that may use the credentials in `existing` (none for an unknown user).
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Internal`] when the options cannot be built.
    fn start_authentication(
        &self,
        existing: &[PasskeyRecord],
    ) -> Result<StartedCeremony, PasskeyError>;

    /// The credential id (unpadded base64url) of the credential in `credential`.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::BadRequest`] when `credential` is not a credential.
    fn credential_id(&self, credential: &str) -> Result<String, PasskeyError>;

    /// Verifies the attestation `credential` against `challenge` and returns the record to
    /// store.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::BadRequest`] for a payload that is not an attestation and
    /// [`PasskeyError::Rejected`] when the ceremony does not verify.
    fn verify_attestation(
        &self,
        challenge: &PasskeyChallenge,
        credential: &str,
    ) -> Result<PasskeyRecord, PasskeyError>;

    /// Verifies the assertion `credential` against `challenge` and the `stored` record, and
    /// returns the record after the sign-in (counter and backup flags advanced).
    ///
    /// # Errors
    ///
    /// [`PasskeyError::BadRequest`] for a payload that is not an assertion and
    /// [`PasskeyError::Rejected`] when the ceremony does not verify.
    fn verify_assertion(
        &self,
        challenge: &PasskeyChallenge,
        credential: &str,
        stored: &PasskeyRecord,
    ) -> Result<PasskeyRecord, PasskeyError>;
}
