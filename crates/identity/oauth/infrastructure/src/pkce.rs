//! The SHA-256 digest of PKCE.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use oauth_domain::pkce::ChallengeDigest;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

/// The digest of League's `S256Verifier` and the comparison of its `hash_equals`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sha256Challenges;

impl Sha256Challenges {
    /// Creates the digest.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ChallengeDigest for Sha256Challenges {
    fn s256(&self, verifier: &str) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
    }

    fn equal(&self, left: &str, right: &str) -> bool {
        left.as_bytes().ct_eq(right.as_bytes()).into()
    }
}

#[cfg(test)]
mod tests;
