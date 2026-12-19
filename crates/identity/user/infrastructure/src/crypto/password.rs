//! Password hashing with Argon2id, and the verification of the bcrypt hashes of the PHP service.

use std::sync::OnceLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _, generate_salt};
use argon2::{Algorithm, Argon2, Params, Version};
use tokio::sync::Semaphore;

use user_domain::credential::{HashingFailed, PasswordHasher};

/// The memory cost of a new hash, in KiB: the OWASP Password Storage Cheat Sheet setting of 19 MiB.
pub const MEMORY_KIB: u32 = 19_456;

/// The number of passes of a new hash: the OWASP setting that goes with 19 MiB.
pub const ITERATIONS: u32 = 2;

/// The number of lanes of a new hash.
pub const PARALLELISM: u32 = 1;

/// Hashes passwords with Argon2id on a blocking thread, with the configured parameters.
///
/// A new hash is a PHC string (`$argon2id$v=19$m=...,t=...,p=...$...`). Hashes of the PHP service
/// (bcrypt, `$2y$` and `$2b$`, of any cost) still verify, and so does an Argon2id hash of other
/// parameters, which it reads from the hash itself; every such hash reports that it needs a
/// re-hash, so that the next successful sign-in replaces it.
#[derive(Debug, Clone, Copy)]
pub struct Argon2PasswordHasher {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
}

impl Default for Argon2PasswordHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Argon2PasswordHasher {
    /// Creates the hasher with the OWASP parameters.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_params(MEMORY_KIB, ITERATIONS, PARALLELISM)
    }

    /// Creates a hasher with the parameters of the environment, which tests lower to stay fast.
    #[must_use]
    pub const fn with_params(memory_kib: u32, iterations: u32, parallelism: u32) -> Self {
        Self {
            memory_kib,
            iterations,
            parallelism,
        }
    }

    fn params(&self) -> Result<Params, HashingFailed> {
        Params::new(self.memory_kib, self.iterations, self.parallelism, None).map_err(failed)
    }

    /// Hashes `plain_password` on the calling thread, for the one hash that is made at startup.
    ///
    /// # Errors
    ///
    /// [`HashingFailed`] when the parameters are not valid for Argon2.
    pub fn hash_now(self, plain_password: &str) -> Result<String, HashingFailed> {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params()?)
            .hash_password_with_salt(plain_password.as_bytes(), &generate_salt())
            .map(|hash| hash.to_string())
            .map_err(failed)
    }

    async fn hash_blocking(&self, plain_password: &str) -> Result<String, HashingFailed> {
        let plain_password = plain_password.to_owned();
        let hasher = *self;
        run_blocking(move || hasher.hash_now(&plain_password)).await?
    }

    async fn verify_blocking(
        &self,
        hash: &str,
        plain_password: &str,
    ) -> Result<bool, HashingFailed> {
        let hash = hash.to_owned();
        let plain_password = plain_password.to_owned();
        run_blocking(move || verify_any(&hash, &plain_password)).await
    }
}

/// Verifies `plain_password` against an Argon2 or a bcrypt hash; any other text never matches.
fn verify_any(hash: &str, plain_password: &str) -> bool {
    if hash.starts_with("$argon2") {
        Argon2::default()
            .verify_password(plain_password.as_bytes(), hash)
            .is_ok()
    } else if hash.starts_with("$2") {
        // Like PHP, a bcrypt hash never verifies a password with a NUL character.
        !plain_password.contains('\0') && bcrypt::verify(plain_password, hash).unwrap_or(false)
    } else {
        false
    }
}

#[async_trait::async_trait]
impl PasswordHasher for Argon2PasswordHasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        self.hash_blocking(plain_password).await
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        self.verify_blocking(hash, plain_password).await
    }

    fn needs_rehash(&self, hash: &str) -> bool {
        let Ok(parsed) = PasswordHash::new(hash) else {
            return true;
        };
        let Ok(stored) = Params::try_from(&parsed) else {
            return true;
        };
        parsed.algorithm != argon2::ARGON2ID_IDENT
            || stored.m_cost() != self.memory_kib
            || stored.t_cost() != self.iterations
            || stored.p_cost() != self.parallelism
    }
}

/// The most memory-hard or bcrypt computations that run at once: one per CPU, so that a burst of sign-ins
/// queues instead of filling the blocking pool of the runtime (512 threads) with CPU-bound work. The
/// memory in use is bounded by this many times the memory cost of a hash (19 MiB by default).
fn permits() -> &'static Semaphore {
    static PERMITS: OnceLock<Semaphore> = OnceLock::new();
    PERMITS.get_or_init(|| {
        Semaphore::new(std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get))
    })
}

/// Runs `work` on a blocking thread, at most one per CPU at a time.
pub(super) async fn run_blocking<T, F>(work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    run_bounded(permits(), work).await
}

/// Runs `work` on a blocking thread once `limit` has a permit; the permit is held until it ends.
pub(super) async fn run_bounded<T, F>(limit: &Semaphore, work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let _permit = limit.acquire().await.map_err(failed)?;
    tokio::task::spawn_blocking(work).await.map_err(failed)
}

/// A hashing failure with the text of its cause, which never holds the secret.
pub(super) fn failed(cause: impl std::fmt::Display) -> HashingFailed {
    HashingFailed {
        reason: cause.to_string(),
    }
}

#[cfg(test)]
mod tests;
