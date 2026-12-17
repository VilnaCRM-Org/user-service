//! The credential an authenticator registered for a user.

use std::time::SystemTime;

use uuid::Uuid;

/// The label a credential gets when the client gives none.
pub const DEFAULT_LABEL: &str = "Passkey";

/// Whether a credential may be backed up, and whether it is backed up now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backup {
    /// Whether the credential may be backed up (`backupEligible`).
    pub eligible: bool,
    /// Whether the credential is backed up now (`backupStatus`).
    pub status: bool,
}

/// What the verifier needs of a credential and learns from a ceremony: the PHP `CredentialRecord`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRecord {
    /// The credential id, in unpadded base64url (`publicKeyCredentialId`).
    pub credential_id: String,
    /// The public key as a COSE key in CBOR, the bytes of the PHP `credentialPublicKey`.
    pub public_key: Vec<u8>,
    /// The signature counter (`counter`).
    pub sign_count: u32,
    /// The transports the authenticator reported, as the WebAuthn names (`transports`).
    pub transports: Vec<String>,
    /// The authenticator model (`aaguid`).
    pub aaguid: Uuid,
    /// The attestation type, `none` for every credential of this service (`attestationType`).
    pub attestation_type: String,
    /// The backup flags of the credential (`backupEligible`, `backupStatus`).
    pub backup: Backup,
    /// Whether the registration verified the user (`uvInitialized`).
    pub uv_initialized: bool,
    /// The user handle: the bytes of the user id text the options carried (`userHandle`).
    pub user_handle: Vec<u8>,
}

impl PasskeyRecord {
    /// The part of the record that a sign-in changes, which the store compares before it writes.
    #[must_use]
    pub const fn usage(&self) -> PasskeyUsage {
        PasskeyUsage {
            sign_count: self.sign_count,
            backup: self.backup,
        }
    }
}

/// What a sign-in advances in a record; the store writes a new one only when the stored one is
/// still the one the sign-in started from, so the counter never rolls back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasskeyUsage {
    /// The signature counter.
    pub sign_count: u32,
    /// The backup flags.
    pub backup: Backup,
}

/// A credential of a user as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyCredential {
    /// The identifier of the row.
    pub id: String,
    /// The owner, as text.
    pub user_id: String,
    /// What the verifier keeps.
    pub record: PasskeyRecord,
    /// The name the user gave it.
    pub label: String,
    /// When it was registered.
    pub created_at: SystemTime,
    /// When it last signed in.
    pub last_used_at: Option<SystemTime>,
}

impl PasskeyCredential {
    /// A credential registered at `created_at`; a label that is blank once trimmed is the default.
    #[must_use]
    pub fn register(
        id: String,
        user_id: String,
        record: PasskeyRecord,
        label: &str,
        created_at: SystemTime,
    ) -> Self {
        let label = label.trim();
        Self {
            id,
            user_id,
            record,
            label: if label.is_empty() {
                DEFAULT_LABEL.to_owned()
            } else {
                label.to_owned()
            },
            created_at,
            last_used_at: None,
        }
    }

    /// The credential after a sign-in: the new record and the time of use.
    #[must_use]
    pub fn used(self, record: PasskeyRecord, used_at: SystemTime) -> Self {
        Self {
            record,
            last_used_at: Some(used_at),
            ..self
        }
    }
}
