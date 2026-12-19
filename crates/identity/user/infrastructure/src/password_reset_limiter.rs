//! The `password_reset` limiter: the requests of one e-mail address, counted in the token buckets
//! of the rate limiters.
//!
//! The PHP service counted them in a decorator of the command handler, per normalised address and
//! whether or not the address has an account, so the limit says nothing about the accounts. The
//! key of the bucket is the one the gate gives its e-mail limiters (`<limiter>:email:<address>`),
//! and the store keeps it hashed.

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use user_domain::password_reset::{Admission, LimiterUnavailable, PasswordResetLimiter};

/// The name of the limiter in the catalogue of the rate limiters.
pub const LIMITER: &str = "password_reset";

/// Counts the requests of an address in a token bucket.
#[derive(Debug, Clone)]
pub struct BucketPasswordResetLimiter {
    store: Arc<dyn TokenBucketStore>,
    spec: BucketSpec,
    clock: Arc<dyn Clock>,
}

impl BucketPasswordResetLimiter {
    /// The limiter over `store`, with the bucket `spec` of the `password_reset` limiter.
    #[must_use]
    pub fn new(store: Arc<dyn TokenBucketStore>, spec: BucketSpec, clock: Arc<dyn Clock>) -> Self {
        Self { store, spec, clock }
    }
}

#[async_trait]
impl PasswordResetLimiter for BucketPasswordResetLimiter {
    async fn admit(&self, normalized_email: &str) -> Result<Admission, LimiterUnavailable> {
        let key = format!("{LIMITER}:email:{normalized_email}");
        match self.store.consume(&key, self.spec, self.clock.now()).await {
            Ok(Consumption::Accepted) => Ok(Admission::Allowed),
            Ok(Consumption::Rejected { .. }) => Ok(Admission::Limited),
            Err(_unavailable) => Err(LimiterUnavailable),
        }
    }
}

/// Lets every request pass: the limiter of a service that has no buckets, as the gate does.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnlimitedPasswordResets;

#[async_trait]
impl PasswordResetLimiter for UnlimitedPasswordResets {
    async fn admit(&self, _normalized_email: &str) -> Result<Admission, LimiterUnavailable> {
        Ok(Admission::Allowed)
    }
}

#[cfg(test)]
mod tests;
