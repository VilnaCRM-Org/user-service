//! The ports of credential cryptography: password and recovery-code hashing, secret encryption,
//! random tokens and token hashes.
//!
//! The algorithms and their parameters belong to the infrastructure layer. This module fixes what
//! the application layer may ask for.

pub mod error;

use std::fmt::Debug;

pub use error::{CipherError, HashingFailed};

/// Hashes and verifies passwords.
///
/// Hashing is CPU-bound, so an implementation runs it off the async executor.
#[async_trait::async_trait]
pub trait PasswordHasher: Debug + Send + Sync {
    /// Hashes `plain_password` with a fresh salt.
    ///
    /// # Errors
    ///
    /// Returns [`HashingFailed`] when the password cannot be hashed.
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed>;

    /// Whether `plain_password` belongs to `hash`; a text that is not a known hash never matches.
    ///
    /// # Errors
    ///
    /// Returns [`HashingFailed`] when the check could not run.
    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed>;

    /// Whether `hash` is not in the current form (algorithm and cost) and must be replaced after
    /// a successful sign-in.
    fn needs_rehash(&self, hash: &str) -> bool;
}

/// Hashes and verifies two-factor recovery codes.
#[async_trait::async_trait]
pub trait RecoveryCodeHasher: Debug + Send + Sync {
    /// Hashes `code`, ignoring its case.
    ///
    /// # Errors
    ///
    /// Returns [`HashingFailed`] when the code cannot be hashed.
    async fn hash(&self, code: &str) -> Result<String, HashingFailed>;

    /// Whether `code` belongs to `hash`, ignoring its case.
    ///
    /// # Errors
    ///
    /// Returns [`HashingFailed`] when the check could not run.
    async fn matches(&self, code: &str, hash: &str) -> Result<bool, HashingFailed>;
}

/// Encrypts the secrets that the service must read back, such as the two-factor secret.
pub trait SecretCipher: Debug + Send + Sync {
    /// Encrypts `plaintext` with a fresh IV.
    ///
    /// # Errors
    ///
    /// Returns [`CipherError`] when the text cannot be encrypted.
    fn encrypt(&self, plaintext: &str) -> Result<String, CipherError>;

    /// Decrypts a text that [`SecretCipher::encrypt`] produced under the same key.
    ///
    /// # Errors
    ///
    /// Returns [`CipherError`] when the payload is malformed, was encrypted under another key or
    /// was changed.
    fn decrypt(&self, payload: &str) -> Result<String, CipherError>;
}

/// Creates the random values of single-use tokens.
pub trait TokenGenerator: Debug + Send + Sync {
    /// A token of `byte_length` random bytes in lower-case hexadecimal.
    fn generate(&self, byte_length: usize) -> String;

    /// A token of `byte_length` random bytes in unpadded URL-safe base64 (`A-Z a-z 0-9 - _`), the
    /// alphabet of the opaque tokens of the PHP service.
    fn generate_url_safe(&self, byte_length: usize) -> String;
}

/// The one-way form in which a token is stored.
pub trait TokenHash: Debug + Send + Sync {
    /// The hash of `token`, 64 lower-case hexadecimal characters.
    fn digest(&self, token: &str) -> String;

    /// Whether `candidate` is the token whose hash is `stored_hash`; the comparison takes the same
    /// time for every input and the stored hash itself never matches.
    fn matches(&self, candidate: &str, stored_hash: &str) -> bool;
}
