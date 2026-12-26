//! Recovery-code hashing with Argon2id.

use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _, generate_salt};
use argon2::{Algorithm, Argon2, Params, Version};
use user_domain::credential::{HashingFailed, RecoveryCodeHasher};

use super::client_gate::admit;
use super::password::{default_max_waiters, failed, run_blocking, run_queued};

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
    /// How many checks may wait for a CPU; `None` is the default of the password hasher.
    max_waiters: Option<usize>,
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
            max_waiters: None,
        }
    }

    /// Bounds the checks that wait for a CPU to `max_waiters`; the next one fails at once with a
    /// busy [`HashingFailed`].
    #[must_use]
    pub const fn with_max_waiters(mut self, max_waiters: usize) -> Self {
        self.max_waiters = Some(max_waiters);
        self
    }

    async fn hash_blocking(&self, code: &str) -> Result<String, HashingFailed> {
        let held = admit()?;
        let normalised = code.to_lowercase();
        let hasher = *self;
        run_blocking(move || {
            let _held = held;
            hasher.hash_code(&normalised)
        })
        .await?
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
        let held = admit()?;
        let normalised = code.to_lowercase();
        let hash = hash.to_owned();
        // The check of a code of sign-in is bounded like the check of a password: up to eight of
        // them run per attempt, and an overload must be refused, not queued without limit.
        let queue = self.max_waiters.unwrap_or_else(default_max_waiters);
        run_queued(queue, move || {
            let _held = held;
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
