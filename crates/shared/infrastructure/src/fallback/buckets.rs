//! The token buckets with a standby.

use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::Metrics;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, Rejection, TokenBucketStore};

use super::guard::ValkeyGuard;
use super::standby::{Recorder, StoreUse};

/// The start of the names of the limiters that count the mails a user asks for again.
const RESEND_LIMITERS: &str = "resend_";

/// Takes the tokens from Valkey, and from the database when Valkey does not answer.
///
/// A script that timed out may have run, so its token can be taken twice, once in each store; a
/// request is never let through uncounted. The buckets of the database are full when an outage
/// begins and are kept when it ends, so any number of switches inside one interval of a limiter gives
/// a client at most one more budget.
#[derive(Debug, Clone)]
pub struct FallbackBuckets {
    primary: Arc<dyn TokenBucketStore>,
    standby: Arc<dyn TokenBucketStore>,
    recorder: Recorder,
}

impl FallbackBuckets {
    /// The buckets of `primary` behind `guard`, with `standby` in its place.
    #[must_use]
    pub fn new(
        primary: Arc<dyn TokenBucketStore>,
        standby: Arc<dyn TokenBucketStore>,
        guard: Arc<ValkeyGuard>,
        metrics: Arc<dyn Metrics>,
    ) -> Self {
        Self {
            primary,
            standby,
            recorder: Recorder { guard, metrics },
        }
    }

    async fn take(
        &self,
        buckets: &[(String, BucketSpec)],
        now: SystemTime,
    ) -> Result<Option<Rejection>, KeyValueError> {
        let primary = self.primary.consume_in_order(buckets, now);
        if let Ok(answer) = self.recorder.guard.call(primary).await {
            return Ok(answer);
        }
        let standby = self.standby.consume_in_order(buckets, now);
        self.recorder.instead(purpose(buckets), standby).await
    }
}

/// What a sequence of buckets is for: a resend when one of them counts the resends.
fn purpose(buckets: &[(String, BucketSpec)]) -> StoreUse {
    if buckets
        .iter()
        .any(|(key, _spec)| key.starts_with(RESEND_LIMITERS))
    {
        StoreUse::Resend
    } else {
        StoreUse::RateLimit
    }
}

#[async_trait::async_trait]
impl TokenBucketStore for FallbackBuckets {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        let taken = self.take(&[(key.to_owned(), spec)], now).await?;
        Ok(taken.map_or(
            Consumption::Accepted,
            |Rejection { retry_after, .. }| Consumption::Rejected { retry_after },
        ))
    }

    async fn consume_in_order(
        &self,
        buckets: &[(String, BucketSpec)],
        now: SystemTime,
    ) -> Result<Option<Rejection>, KeyValueError> {
        self.take(buckets, now).await
    }
}

#[cfg(test)]
mod tests;
