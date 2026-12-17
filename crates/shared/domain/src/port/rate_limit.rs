//! Token-bucket port of the rate limiters.
//!
//! The Valkey adapter implements it with one script, so a consumption is one round trip and
//! atomic; the clock is passed in so that the bucket refills by the clock of the caller and tests
//! stand still.

use std::time::{Duration, SystemTime};

use crate::port::kv::KeyValueError;

/// The size and the refill rate of a bucket: `max_requests` per `interval`, refilled continuously.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BucketSpec {
    /// The capacity of the bucket and the number of tokens that one interval refills.
    pub max_requests: u32,
    /// The time in which an empty bucket fills up.
    pub interval: Duration,
}

/// What consuming one token answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumption {
    /// A token was taken.
    Accepted,
    /// The bucket is empty; the next token is due after `retry_after`.
    Rejected {
        /// The time until one token has refilled.
        retry_after: Duration,
    },
}

/// Buckets that live in a shared store.
#[async_trait::async_trait]
pub trait TokenBucketStore: std::fmt::Debug + Send + Sync {
    /// Takes one token from the bucket `key` at `now`; a bucket that does not exist starts full.
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError>;
}
