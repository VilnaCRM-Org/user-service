//! The stored form of a client secret and the port that creates and checks it.
//!
//! The PHP service kept the secret of a client in clear text (League's `secret` field, compared
//! with `hash_equals`). The Rust service stores only the SHA-256 digest: the secrets are random
//! machine-made values of 224 bits or more, so a fast digest is sufficient and a slow password hash
//! would only cost the token endpoint time on every call. [`ClientSecretHash::parse`] checks the
//! form of a stored digest (64 lower-case hexadecimal characters) and nothing more: it cannot tell a
//! digest from a clear-text secret that happens to have that form, such as PHP's
//! `bin2hex(random_bytes(32))`. Hashing a clear-text secret is the job of the caller, and the
//! import of the PHP clients hashes each secret on the way in.

use std::fmt::Debug;

/// The length of a SHA-256 digest in lower-case hexadecimal.
pub const DIGEST_LENGTH: usize = 64;

/// The text is not the stored form of a client secret.
///
/// The rejected text is not part of the error: it may be a clear-text secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a stored client secret is {DIGEST_LENGTH} lower-case hexadecimal characters")]
pub struct InvalidSecretHash;

/// The SHA-256 digest of a client secret, 64 lower-case hexadecimal characters.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientSecretHash(String);

impl ClientSecretHash {
    /// Accepts `value` as the stored form of a secret.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSecretHash`] for any text that is not 64 lower-case hexadecimal characters,
    /// which keeps a clear-text secret out of the store.
    pub fn parse(value: &str) -> Result<Self, InvalidSecretHash> {
        let is_digest = value.len() == DIGEST_LENGTH
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if is_digest {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidSecretHash)
        }
    }

    /// The stored form of the 32 bytes of a SHA-256 digest.
    #[must_use]
    pub fn from_digest(bytes: [u8; 32]) -> Self {
        Self(
            bytes
                .iter()
                .flat_map(|byte| [byte >> 4, byte & 0x0f])
                .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
                .collect(),
        )
    }

    /// The digest text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Debug for ClientSecretHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientSecretHash(..)")
    }
}

/// Creates and checks the stored form of client secrets.
pub trait ClientSecretHasher: Debug + Send + Sync {
    /// The stored form of `secret`.
    fn hash(&self, secret: &str) -> ClientSecretHash;

    /// Whether `candidate` is the secret behind `stored`; the comparison takes the same time for
    /// every candidate of the same length.
    fn matches(&self, candidate: &str, stored: &ClientSecretHash) -> bool;
}

#[cfg(test)]
mod tests;
