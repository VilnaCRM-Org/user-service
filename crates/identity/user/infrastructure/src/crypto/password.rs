//! Password hashing with Argon2id, and the verification of the bcrypt hashes of the PHP service.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _, generate_salt};
use argon2::{Algorithm, Argon2, Params, Version};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};

use user_domain::credential::{HashingFailed, PasswordHasher};

use super::client_gate::{admit, note_busy};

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
    /// How many hashes may wait for a permit; `None` is [`QUEUE_PER_PERMIT`] times the permits.
    max_waiters: Option<usize>,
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
            max_waiters: None,
        }
    }

    /// Bounds the hashes that wait for a CPU to `max_waiters`; the next one fails at once with a
    /// busy [`HashingFailed`].
    #[must_use]
    pub const fn with_max_waiters(mut self, max_waiters: usize) -> Self {
        self.max_waiters = Some(max_waiters);
        self
    }

    fn queue(&self) -> usize {
        self.max_waiters.unwrap_or_else(default_max_waiters)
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
        let held = admit()?;
        let plain_password = plain_password.to_owned();
        let hasher = *self;
        // A new hash serves a write of an account (registration, a batch, a password change, a
        // reset). It takes a place in the share of the hashes first, so that a batch of them leaves
        // CPUs to the checks of sign-in, and its queue is bounded like theirs: the hash that finds
        // the queue full is refused at once with a busy failure. The queue is never shorter than
        // `MIN_HASH_QUEUE`, so that a batch registration (up to 100 users, each hashed) waits its
        // turn on a small machine instead of failing.
        run_hashing(self.queue().max(MIN_HASH_QUEUE), move || {
            let _held = held;
            hasher.hash_now(&plain_password)
        })
        .await?
    }

    async fn verify_blocking(
        &self,
        hash: &str,
        plain_password: &str,
    ) -> Result<bool, HashingFailed> {
        let held = admit()?;
        let hash = hash.to_owned();
        let plain_password = plain_password.to_owned();
        run_queued(self.queue(), move || {
            let _held = held;
            verify_any(&hash, &plain_password)
        })
        .await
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

/// The fewest new hashes that may wait for a place in the share of the hashes, whatever
/// `PASSWORD_HASH_MAX_WAITERS` is: room for a full batch registration and the registrations that
/// arrive beside it.
pub(super) const MIN_HASH_QUEUE: usize = 256;

/// How many hashes may wait per permit when the queue is not configured.
const QUEUE_PER_PERMIT: usize = 64;

/// The CPUs of the machine, which is the number of hashes that run at once.
fn cpus() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

pub(super) fn default_max_waiters() -> usize {
    cpus().saturating_mul(QUEUE_PER_PERMIT)
}

/// The permits of the running hashes and the count of those that wait for one.
pub(super) struct Limiter {
    permits: Arc<Semaphore>,
    waiting: AtomicUsize,
}

/// A place in the queue, given back when the wait ends or is abandoned.
struct Place<'a>(&'a AtomicUsize);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Limiter {
    pub(super) fn new(permits: usize) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(permits)),
            waiting: AtomicUsize::new(0),
        }
    }

    /// A permit at once when one is free, else after a wait of the queue; a busy failure at once
    /// when `max_waiters` hashes already wait.
    async fn acquire(&self, max_waiters: usize) -> Result<OwnedSemaphorePermit, HashingFailed> {
        match Arc::clone(&self.permits).try_acquire_owned() {
            Ok(permit) => return Ok(permit),
            Err(TryAcquireError::Closed) => return Err(failed(TryAcquireError::Closed)),
            Err(TryAcquireError::NoPermits) => {}
        }
        let before = self.waiting.fetch_add(1, Ordering::SeqCst);
        let _place = Place(&self.waiting);
        if before >= max_waiters {
            note_busy();
            return Err(HashingFailed::busy());
        }
        Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(failed)
    }
}

/// The most memory-hard or bcrypt computations that run at once: one per CPU, so that a burst of sign-ins
/// queues instead of filling the blocking pool of the runtime (512 threads) with CPU-bound work. The
/// memory in use is bounded by this many times the memory cost of a hash (19 MiB by default).
fn limiter() -> &'static Limiter {
    static LIMITER: OnceLock<Limiter> = OnceLock::new();
    LIMITER.get_or_init(|| Limiter::new(cpus()))
}

/// The most new hashes that run at once: half the CPUs, at least one, so that the checks of sign-in
/// keep the other half whatever the load of hashing is.
fn hash_limiter() -> &'static Limiter {
    static LIMITER: OnceLock<Limiter> = OnceLock::new();
    LIMITER.get_or_init(|| Limiter::new(hash_share()))
}

/// The longest a test of the hashers may take. A hash that waits for a permit that never comes back
/// fails its test then and does not hang it.
#[cfg(test)]
pub(super) const TEST_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

/// The permits of the CPUs, for the tests of the other hashers of the module.
#[cfg(test)]
pub(super) fn limiter_for_tests() -> &'static Semaphore {
    &limiter().permits
}

/// The permits of the share of the hashes, for the tests of the module.
#[cfg(test)]
pub(super) fn hash_limiter_for_tests() -> &'static Semaphore {
    &hash_limiter().permits
}

/// The permits of [`hash_limiter`].
fn hash_share() -> usize {
    (cpus() / 2).max(1)
}

/// Runs `work` like [`run_queued`], after a place in the share of the hashes: at most
/// [`hash_share`] new hashes run at once, with at most `max_waiters` others waiting for the share.
pub(super) async fn run_hashing<T, F>(max_waiters: usize, work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    run_shared(hash_limiter(), max_waiters, work).await
}

/// Runs `work` in the place that `share` gives, on the CPUs of [`limiter`]; the wait for a CPU is
/// not bounded again, because the places of the share bound how many wait there.
pub(super) async fn run_shared<T, F>(
    share: &Limiter,
    max_waiters: usize,
    work: F,
) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let place = share.acquire(max_waiters).await?;
    run_blocking(move || {
        let _place = place;
        work()
    })
    .await
}

/// Runs `work` on a blocking thread, at most one per CPU at a time; it waits for a CPU however many
/// calls already wait. Only work that is bounded elsewhere may use it.
pub(super) async fn run_blocking<T, F>(work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    run_queued(usize::MAX, work).await
}

/// Runs `work` like [`run_blocking`], with at most `max_waiters` others waiting for a CPU.
pub(super) async fn run_queued<T, F>(max_waiters: usize, work: F) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    run_bounded(limiter(), max_waiters, work).await
}

/// Runs `work` on a blocking thread once `limit` has a permit; the permit is held until the work
/// ends, also when the caller stops waiting for it.
/// Fails at once with a busy failure when `max_waiters` calls already wait for a permit.
pub(super) async fn run_bounded<T, F>(
    limit: &Limiter,
    max_waiters: usize,
    work: F,
) -> Result<T, HashingFailed>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = limit.acquire(max_waiters).await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(failed)
}

/// A hashing failure with the text of its cause, which never holds the secret.
pub(super) fn failed(cause: impl std::fmt::Display) -> HashingFailed {
    HashingFailed {
        reason: cause.to_string(),
    }
}

#[cfg(test)]
mod tests;
