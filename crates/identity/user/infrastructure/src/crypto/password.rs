//! Password hashing with bcrypt.

use std::str::FromStr as _;
use std::sync::OnceLock;

use tokio::sync::Semaphore;

use user_domain::credential::{HashingFailed, PasswordHasher};

/// The bcrypt cost of a hasher that is not given one: the cost of the PHP service in production.
/// The service reads the cost of its environment from `PASSWORD_HASH_COST`.
pub const BCRYPT_COST: u32 = 15;

/// Hashes passwords with bcrypt on a blocking thread, at the configured cost.
///
/// Hashes of the PHP service (`$2y$`) and new hashes (`$2b$`) verify alike; a hash of another cost
/// or another algorithm verifies when it can and reports that it needs a re-hash. Like PHP, the
/// hasher refuses a password with a NUL character and never verifies one.
#[derive(Debug, Clone, Copy)]
pub struct BcryptPasswordHasher {
    cost: u32,
}

impl Default for BcryptPasswordHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl BcryptPasswordHasher {
    /// Creates the hasher with the default cost, [`BCRYPT_COST`].
    #[must_use]
    pub const fn new() -> Self {
        Self::with_cost(BCRYPT_COST)
    }

    /// Creates a hasher of the cost of the environment.
    #[must_use]
    pub const fn with_cost(cost: u32) -> Self {
        Self { cost }
    }

    /// Hashes `plain_password` on the calling thread, for the one hash that is made at startup.
    ///
    /// # Errors
    ///
    /// [`HashingFailed`] when the password has a NUL character or the cost is not a bcrypt cost.
    pub fn hash_now(self, plain_password: &str) -> Result<String, HashingFailed> {
        bcrypt::hash(plain_password, self.cost).map_err(failed)
    }

    async fn hash_blocking(&self, plain_password: &str) -> Result<String, HashingFailed> {
        if plain_password.contains('\0') {
            return Err(failed("a bcrypt password must not contain a NUL character"));
        }
        let plain_password = plain_password.to_owned();
        let cost = self.cost;
        run_blocking(move || bcrypt::hash(plain_password, cost))
            .await?
            .map_err(failed)
    }

    async fn verify_blocking(
        &self,
        hash: &str,
        plain_password: &str,
    ) -> Result<bool, HashingFailed> {
        if plain_password.contains('\0') {
            return Ok(false);
        }
        let hash = hash.to_owned();
        let plain_password = plain_password.to_owned();
        let verified = run_blocking(move || bcrypt::verify(plain_password, &hash)).await?;
        Ok(verified.unwrap_or(false))
    }
}

#[async_trait::async_trait]
impl PasswordHasher for BcryptPasswordHasher {
    async fn hash(&self, plain_password: &str) -> Result<String, HashingFailed> {
        self.hash_blocking(plain_password).await
    }

    async fn verify(&self, hash: &str, plain_password: &str) -> Result<bool, HashingFailed> {
        self.verify_blocking(hash, plain_password).await
    }

    fn needs_rehash(&self, hash: &str) -> bool {
        bcrypt::HashParts::from_str(hash).map_or(true, |parts| parts.get_cost() != self.cost)
    }
}

/// The most bcrypt computations that run at once: one per CPU, so that a burst of sign-ins queues
/// instead of filling the blocking pool of the runtime (512 threads) with CPU-bound work.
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
