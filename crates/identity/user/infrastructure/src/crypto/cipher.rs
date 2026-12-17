//! Secret encryption with AES-256-GCM.

use aes_gcm::aead::{Aead as _, KeyInit as _};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rand::RngExt as _;
use user_domain::credential::{CipherError, SecretCipher};

const IV_LENGTH: usize = 12;
const TAG_LENGTH: usize = 16;
const MAX_KEY_ID_LENGTH: usize = 32;

/// Encrypts secrets with AES-256-GCM under one key.
///
/// The output is `<key id>:<base64 of IV (12) ‖ tag (16) ‖ ciphertext>`. A payload that names
/// another key identifier is refused before any decryption; a payload under the same identifier
/// but another key fails authentication. A payload without an identifier is read as the PHP
/// `TwoFactorSecretEncryptor` wrote it: the base64 of the same layout, under the same key, with
/// no associated data.
pub struct AesGcmSecretCipher {
    key_id: String,
    cipher: Aes256Gcm,
}

impl std::fmt::Debug for AesGcmSecretCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AesGcmSecretCipher")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

impl AesGcmSecretCipher {
    /// Creates the cipher from a key identifier (1 to 32 letters, digits, `-`, `_` or `.`) and a
    /// key of 32 bytes in base64.
    ///
    /// # Errors
    ///
    /// Returns [`CipherError::InvalidKey`] for an unusable identifier or key.
    pub fn new(key_id: &str, base64_key: &str) -> Result<Self, CipherError> {
        if !is_valid_key_id(key_id) {
            return Err(CipherError::InvalidKey);
        }
        let key = STANDARD
            .decode(base64_key)
            .ok()
            .ok_or(CipherError::InvalidKey)?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .ok()
            .ok_or(CipherError::InvalidKey)?;
        Ok(Self {
            key_id: key_id.to_owned(),
            cipher,
        })
    }

    fn seal(&self, plaintext: &str) -> Result<String, CipherError> {
        let mut iv = Nonce::default();
        rand::rng().fill(iv.as_mut_slice());
        let sealed = self
            .cipher
            .encrypt(&iv, plaintext.as_bytes())
            .ok()
            .ok_or(CipherError::EncryptionFailed)?;
        let (ciphertext, tag) = split_tag(&sealed).ok_or(CipherError::EncryptionFailed)?;
        let raw = [iv.as_slice(), tag, ciphertext].concat();
        Ok(format!("{}:{}", self.key_id, STANDARD.encode(raw)))
    }

    fn open(&self, payload: &str) -> Result<String, CipherError> {
        let encoded = match payload.split_once(':') {
            Some((key_id, encoded)) if key_id == self.key_id => encoded,
            Some(_other_key) => return Err(CipherError::UnknownKeyId),
            // The PHP service wrote the bare base64 of `IV ‖ tag ‖ ciphertext` under the same key
            // and no identifier; base64 has no `:`, so the two forms cannot be confused.
            None => payload,
        };
        let raw = STANDARD
            .decode(encoded)
            .ok()
            .ok_or(CipherError::MalformedPayload)?;
        let (iv, rest) = raw
            .split_first_chunk::<IV_LENGTH>()
            .ok_or(CipherError::MalformedPayload)?;
        let (tag, ciphertext) = rest
            .split_first_chunk::<TAG_LENGTH>()
            .filter(|(_, ciphertext)| !ciphertext.is_empty())
            .ok_or(CipherError::MalformedPayload)?;
        let plain = self
            .cipher
            .decrypt(
                &Nonce::from(*iv),
                [ciphertext, tag.as_slice()].concat().as_slice(),
            )
            .ok()
            .ok_or(CipherError::DecryptionFailed)?;
        String::from_utf8(plain)
            .ok()
            .ok_or(CipherError::DecryptionFailed)
    }
}

impl SecretCipher for AesGcmSecretCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, CipherError> {
        self.seal(plaintext)
    }

    fn decrypt(&self, payload: &str) -> Result<String, CipherError> {
        self.open(payload)
    }
}

fn is_valid_key_id(key_id: &str) -> bool {
    !key_id.is_empty()
        && key_id.len() <= MAX_KEY_ID_LENGTH
        && key_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Splits the sealed bytes (ciphertext followed by the tag) into the two parts.
fn split_tag(sealed: &[u8]) -> Option<(&[u8], &[u8])> {
    let split = sealed.len().checked_sub(TAG_LENGTH)?;
    sealed.split_at_checked(split)
}

#[cfg(test)]
mod tests;
