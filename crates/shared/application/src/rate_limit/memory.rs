//! Buckets in the memory of one process: the store of tests and of a single instance.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};

use super::bucket::{Bucket, consume, seconds};

/// A [`TokenBucketStore`] that keeps its buckets in a map.
#[derive(Debug, Default)]
pub struct InMemoryBuckets {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl InMemoryBuckets {
    /// A store without buckets.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn take(&self, key: &str, spec: BucketSpec, now: SystemTime) -> Consumption {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let (bucket, answer) = consume(buckets.get(key).copied(), spec, seconds(now));
        buckets.insert(key.to_owned(), bucket);
        answer
    }
}

#[async_trait::async_trait]
impl TokenBucketStore for InMemoryBuckets {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        Ok(self.take(key, spec, now))
    }
}

#[cfg(test)]
mod tests;
