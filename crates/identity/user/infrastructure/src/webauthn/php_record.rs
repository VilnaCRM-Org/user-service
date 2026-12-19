//! The import of a credential the PHP service stored.
//!
//! PHP kept one `credential_record` per credential: the JSON of the web-auth/webauthn-lib
//! serializer for a `CredentialRecord`. [`import`] reads that JSON into the record this service
//! stores in columns, so the data migration of the passkeys is one call per row and a credential
//! registered in PHP signs in here without the user doing anything.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use user_domain::passkey::{Backup, PasskeyRecord};
use uuid::Uuid;

/// A `credential_record` that cannot be imported.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the PHP credential record cannot be imported: {0}")]
pub struct ImportError(&'static str);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhpRecord {
    public_key_credential_id: String,
    credential_public_key: String,
    user_handle: String,
    #[serde(default)]
    transports: Vec<String>,
    attestation_type: String,
    aaguid: String,
    counter: u32,
    backup_eligible: Option<bool>,
    backup_status: Option<bool>,
    uv_initialized: Option<bool>,
}

/// The base64url text of the PHP serializer, with or without padding.
fn decode(text: &str) -> Result<Vec<u8>, ImportError> {
    URL_SAFE_NO_PAD
        .decode(text.trim_end_matches('='))
        .map_err(|_error| ImportError("a binary member is not base64url"))
}

/// The record that the PHP `credential_record` stands for.
///
/// A flag the PHP record does not have (records written before the flags existed) is `false` for
/// the backup flags and `true` for `uvInitialized`: every credential was registered with user
/// verification required.
///
/// # Errors
///
/// [`ImportError`] when the JSON is not a credential record or a member is malformed.
pub fn import(credential_record: &str) -> Result<PasskeyRecord, ImportError> {
    let record: PhpRecord = serde_json::from_str(credential_record)
        .map_err(|_error| ImportError("the record is not the JSON of a credential record"))?;
    let credential_id = decode(&record.public_key_credential_id)?;
    Ok(PasskeyRecord {
        credential_id: URL_SAFE_NO_PAD.encode(credential_id),
        public_key: decode(&record.credential_public_key)?,
        sign_count: record.counter,
        transports: record.transports,
        aaguid: Uuid::parse_str(&record.aaguid)
            .map_err(|_error| ImportError("the aaguid is not a UUID"))?,
        attestation_type: record.attestation_type,
        backup: Backup {
            eligible: record.backup_eligible.unwrap_or(false),
            status: record.backup_status.unwrap_or(false),
        },
        uv_initialized: record.uv_initialized.unwrap_or(true),
        user_handle: decode(&record.user_handle)?,
    })
}

#[cfg(test)]
mod tests;
