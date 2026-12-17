//! Random tokens and their SHA-256 form.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngExt as _;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use user_domain::credential::{TokenGenerator, TokenHash};

/// Creates tokens from the random generator of the operating system, hex encoded.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomTokenGenerator;

impl RandomTokenGenerator {
    /// Creates the generator.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl TokenGenerator for RandomTokenGenerator {
    fn generate(&self, byte_length: usize) -> String {
        hex(&random_bytes(byte_length))
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        URL_SAFE_NO_PAD.encode(random_bytes(byte_length))
    }
}

fn random_bytes(byte_length: usize) -> Vec<u8> {
    let mut bytes = vec![0_u8; byte_length];
    rand::rng().fill(bytes.as_mut_slice());
    bytes
}

/// Stores tokens as SHA-256 hex digests and compares them in constant time.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sha256TokenHash;

impl Sha256TokenHash {
    /// Creates the hasher.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl TokenHash for Sha256TokenHash {
    fn digest(&self, token: &str) -> String {
        hex(&Sha256::digest(token.as_bytes()))
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        let candidate_hash = self.digest(candidate);
        candidate_hash
            .as_bytes()
            .ct_eq(stored_hash.as_bytes())
            .into()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

#[cfg(test)]
mod tests;
