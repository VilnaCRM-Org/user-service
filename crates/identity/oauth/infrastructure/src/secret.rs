//! The SHA-256 form of client secrets.

use oauth_domain::secret::{ClientSecretHash, ClientSecretHasher};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

/// Stores client secrets as SHA-256 hex digests and compares them in constant time.
///
/// See [`oauth_domain::secret`] for why a fast digest is enough for a machine-made secret.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sha256ClientSecrets;

impl Sha256ClientSecrets {
    /// Creates the hasher.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ClientSecretHasher for Sha256ClientSecrets {
    fn hash(&self, secret: &str) -> ClientSecretHash {
        ClientSecretHash::from_digest(Sha256::digest(secret.as_bytes()).into())
    }

    fn matches(&self, candidate: &str, stored: &ClientSecretHash) -> bool {
        self.hash(candidate)
            .as_str()
            .as_bytes()
            .ct_eq(stored.as_str().as_bytes())
            .into()
    }
}

#[cfg(test)]
mod tests;
