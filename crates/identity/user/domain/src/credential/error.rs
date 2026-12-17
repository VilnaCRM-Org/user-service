//! The errors of credential cryptography.

/// A hash could not be computed or checked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("hashing failed: {reason}")]
pub struct HashingFailed {
    /// What went wrong, without the secret.
    pub reason: String,
}

/// A secret could not be encrypted or decrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CipherError {
    /// The key is not 32 bytes of base64 or its identifier is not usable.
    #[error("the encryption key is invalid")]
    InvalidKey,
    /// The payload does not have the form of an encrypted secret.
    #[error("the encrypted payload is malformed")]
    MalformedPayload,
    /// The payload was encrypted under another key identifier.
    #[error("the encrypted payload belongs to another key")]
    UnknownKeyId,
    /// The text could not be encrypted.
    #[error("the secret could not be encrypted")]
    EncryptionFailed,
    /// The payload was changed or encrypted under another key.
    #[error("the secret could not be decrypted")]
    DecryptionFailed,
}

#[cfg(test)]
mod tests;
