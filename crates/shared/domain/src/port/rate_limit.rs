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

/// The bucket of a sequence that refused: its position in the sequence and the time until a token
/// is back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejection {
    /// The position of the empty bucket in the sequence.
    pub index: usize,
    /// The time until one token has refilled.
    pub retry_after: Duration,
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

    /// Takes one token from each bucket of `buckets` in order, at `now`, and stops at the first
    /// bucket that is empty: the buckets after it are left as they are. Answers the refusal, or
    /// `None` when every bucket gave a token.
    ///
    /// The result is that of calling [`TokenBucketStore::consume`] for each bucket in turn, which
    /// is what this default does. A store that can do it in one round trip overrides it.
    async fn consume_in_order(
        &self,
        buckets: &[(String, BucketSpec)],
        now: SystemTime,
    ) -> Result<Option<Rejection>, KeyValueError> {
        for (index, (key, spec)) in buckets.iter().enumerate() {
            if let Consumption::Rejected { retry_after } = self.consume(key, *spec, now).await? {
                return Ok(Some(Rejection { index, retry_after }));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
