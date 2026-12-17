//! Password hashing with bcrypt.

use std::str::FromStr as _;

use user_domain::credential::{HashingFailed, PasswordHasher};

/// The bcrypt cost of every new hash.
pub const BCRYPT_COST: u32 = 12;

/// Hashes passwords with bcrypt on a blocking thread, at cost 12 unless a test asks for another.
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
    /// Creates the hasher with the production cost, [`BCRYPT_COST`].
    #[must_use]
    pub const fn new() -> Self {
        Self::with_cost(BCRYPT_COST)
    }

    /// Creates a hasher of another cost, which tests use to keep hashing fast.
    #[must_use]
    pub const fn with_cost(cost: u32) -> Self {
        Self { cost }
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

/// Runs `work` on a blocking thread.
pub(super) async fn run_blocking<T, F>(work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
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
