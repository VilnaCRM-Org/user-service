//! Recovery-code hashing with Argon2id.

use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _, generate_salt};
use argon2::{Algorithm, Argon2, Params, Version};
use user_domain::credential::{HashingFailed, RecoveryCodeHasher};

use super::password::{failed, run_blocking};

/// The memory cost, in KiB.
const MEMORY_KIB: u32 = 19_456;

/// The number of passes of a new hash: the minimum of the OWASP Password Storage Cheat Sheet for
/// 19 MiB. The PHP service used four; its hashes carry their own parameters and still verify.
const ITERATIONS: u32 = 2;

/// The number of lanes.
const PARALLELISM: u32 = 1;

/// Hashes recovery codes with Argon2id on a blocking thread, with 19,456 KiB, two passes and one
/// lane unless a test asks for other parameters.
///
/// The case of a code is ignored. A text that is not an Argon2 hash, such as a bare SHA-256 value,
/// never matches.
#[derive(Debug, Clone, Copy)]
pub struct Argon2RecoveryCodeHasher {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
}

impl Default for Argon2RecoveryCodeHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Argon2RecoveryCodeHasher {
    /// Creates the hasher with the production parameters.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_params(MEMORY_KIB, ITERATIONS, PARALLELISM)
    }

    /// Creates a hasher with other parameters, which tests use to keep hashing fast.
    #[must_use]
    pub const fn with_params(memory_kib: u32, iterations: u32, parallelism: u32) -> Self {
        Self {
            memory_kib,
            iterations,
            parallelism,
        }
    }

    async fn hash_blocking(&self, code: &str) -> Result<String, HashingFailed> {
        let normalised = code.to_lowercase();
        let hasher = *self;
        run_blocking(move || hasher.hash_code(&normalised)).await?
    }

    fn hash_code(&self, normalised: &str) -> Result<String, HashingFailed> {
        let params = Params::new(self.memory_kib, self.iterations, self.parallelism, None)
            .map_err(failed)?;
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_with_salt(normalised.as_bytes(), &generate_salt())
            .map(|hash| hash.to_string())
            .map_err(failed)
    }

    async fn matches_blocking(&self, code: &str, hash: &str) -> Result<bool, HashingFailed> {
        let normalised = code.to_lowercase();
        let hash = hash.to_owned();
        run_blocking(move || {
            Argon2::default()
                .verify_password(normalised.as_bytes(), hash.as_str())
                .is_ok()
        })
        .await
    }
}

#[async_trait::async_trait]
impl RecoveryCodeHasher for Argon2RecoveryCodeHasher {
    async fn hash(&self, code: &str) -> Result<String, HashingFailed> {
        self.hash_blocking(code).await
    }

    async fn matches(&self, code: &str, hash: &str) -> Result<bool, HashingFailed> {
        self.matches_blocking(code, hash).await
    }
}

#[cfg(test)]
mod tests;
