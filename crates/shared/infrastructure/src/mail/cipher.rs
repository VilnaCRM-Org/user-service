//! AES-256-GCM encryption of the payload of a mail intent.
//!
//! The raw tokens that a mail carries exist only inside the encrypted payload (FR-33). The sealed
//! text is `<key id>:<base64url of nonce and ciphertext>`; the key id is derived from the key, so a
//! payload sealed with another key is refused by name and never by a failed decryption. The
//! identity of the delivery is the associated data, so a payload cannot be moved to another row.

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead as _, Generate as _, KeyInit as _, Nonce, Payload};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};

/// Bytes of the nonce of AES-GCM.
const NONCE_BYTES: usize = 12;

/// A payload could not be sealed or opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CipherError {
    /// The payload could not be encrypted.
    #[error("the mail payload could not be encrypted")]
    Encrypt,
    /// The payload has no key id, no nonce or is not base64.
    #[error("the mail payload is malformed")]
    Malformed,
    /// The payload was sealed with another key.
    #[error("the mail payload was sealed with another key")]
    UnknownKey,
    /// The payload does not authenticate: it was altered or belongs to another delivery.
    #[error("the mail payload does not authenticate")]
    Decrypt,
}

/// Seals and opens payloads with one key.
#[derive(Clone)]
pub struct PayloadCipher {
    key_id: String,
    cipher: Aes256Gcm,
}

impl std::fmt::Debug for PayloadCipher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PayloadCipher")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

/// The first four bytes of `digest` as a number; a shorter digest never occurs.
fn leading_word(digest: &[u8]) -> u32 {
    digest
        .first_chunk::<4>()
        .map_or(0, |bytes| u32::from_be_bytes(*bytes))
}

impl PayloadCipher {
    /// A cipher whose 256-bit key is the SHA-256 of `secret`.
    #[must_use]
    pub fn new(secret: &str) -> Self {
        let key = Sha256::digest(secret.as_bytes());
        let id = Sha256::digest([b"mail-payload-key-id:".as_slice(), secret.as_bytes()].concat());
        Self {
            key_id: format!("{:08x}", leading_word(id.as_slice())),
            cipher: Aes256Gcm::new(&key),
        }
    }

    /// The id of the key, the prefix of every sealed payload.
    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// Encrypts `plaintext`, binding it to `aad`.
    ///
    /// # Errors
    ///
    /// [`CipherError::Encrypt`] when the system has no randomness or the payload is too long.
    pub fn seal(&self, plaintext: &[u8], aad: &[u8]) -> Result<String, CipherError> {
        let nonce = Nonce::<Aes256Gcm>::try_generate().map_err(|_error| CipherError::Encrypt)?;
        let sealed = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_error| CipherError::Encrypt)?;
        let body = [nonce.as_slice(), sealed.as_slice()].concat();
        Ok(format!("{}:{}", self.key_id, URL_SAFE_NO_PAD.encode(body)))
    }

    /// Decrypts a sealed payload, checking that it was bound to `aad`.
    ///
    /// # Errors
    ///
    /// [`CipherError`] for a malformed payload, another key or a payload that does not
    /// authenticate.
    pub fn open(&self, sealed: &str, aad: &[u8]) -> Result<Vec<u8>, CipherError> {
        let (key_id, body) = sealed.split_once(':').ok_or(CipherError::Malformed)?;
        if key_id != self.key_id {
            return Err(CipherError::UnknownKey);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_error| CipherError::Malformed)?;
        let (nonce, ciphertext) = bytes
            .split_at_checked(NONCE_BYTES)
            .ok_or(CipherError::Malformed)?;
        let nonce = Nonce::<Aes256Gcm>::try_from(nonce).map_err(|_error| CipherError::Malformed)?;
        self.cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|_error| CipherError::Decrypt)
    }
}

#[cfg(test)]
mod tests;
