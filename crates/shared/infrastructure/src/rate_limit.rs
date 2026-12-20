//! The token buckets of the rate limiters in Valkey.
//!
//! A consumption, or a sequence of them, is one Lua script, so it is one round trip and atomic:
//! concurrent requests of many instances never take the same token. The caller passes the time, so every instance
//! refills by its own clock and a test stands still. The script is the algorithm of
//! `shared_application::rate_limit::bucket`.

use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use redis::Script;
use sha2::{Digest as _, Sha256};
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, Rejection, TokenBucketStore};

use crate::valkey::ValkeyStore;

/// The key of the bucket `key` in Valkey: the SHA-256 of it, so that an address, an e-mail or a
/// user id never rests in the store in the clear.
#[must_use]
pub fn storage_key(key: &str) -> String {
    format!(
        "rl:{}",
        URL_SAFE_NO_PAD.encode(Sha256::digest(key.as_bytes()))
    )
}

/// The consume script, loaded by its digest.
static CONSUME: LazyLock<Script> =
    LazyLock::new(|| Script::new(include_str!("rate_limit/consume.lua")));

#[async_trait::async_trait]
impl TokenBucketStore for ValkeyStore {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        let buckets = [(key.to_owned(), spec)];
        Ok(match consume_sequence(self, &buckets, now).await? {
            None => Consumption::Accepted,
            Some(Rejection { retry_after, .. }) => Consumption::Rejected { retry_after },
        })
    }

    async fn consume_in_order(
        &self,
        buckets: &[(String, BucketSpec)],
        now: SystemTime,
    ) -> Result<Option<Rejection>, KeyValueError> {
        consume_sequence(self, buckets, now).await
    }
}

/// Takes a token from each bucket in order with one script call; the script stops at the first
/// empty bucket.
async fn consume_sequence(
    store: &ValkeyStore,
    buckets: &[(String, BucketSpec)],
    now: SystemTime,
) -> Result<Option<Rejection>, KeyValueError> {
    let now = seconds(now).to_string();
    let keys: Vec<String> = buckets
        .iter()
        .map(|(key, _spec)| storage_key(key))
        .collect();
    let arguments: Vec<String> = buckets
        .iter()
        .flat_map(|(_key, spec)| {
            [
                spec.max_requests.to_string(),
                spec.interval.as_secs_f64().to_string(),
                now.clone(),
            ]
        })
        .collect();
    let (refused, retry_ms): (i64, i64) = store.run_script(&CONSUME, &keys, &arguments).await?;
    Ok(answer(refused, retry_ms))
}

/// `time` in seconds since the epoch; a time before the epoch is the epoch.
fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// What the script answered: `0` when every bucket gave a token, else the 1-based position of the
/// empty bucket and the milliseconds until it has a token.
fn answer(refused: i64, retry_ms: i64) -> Option<Rejection> {
    let index = usize::try_from(refused).ok()?.checked_sub(1)?;
    Some(Rejection {
        index,
        retry_after: Duration::from_millis(u64::try_from(retry_ms).unwrap_or_default()),
    })
}

#[cfg(test)]
mod tests;
