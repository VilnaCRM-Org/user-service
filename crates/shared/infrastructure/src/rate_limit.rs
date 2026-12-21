//! The token buckets of the rate limiters in Valkey.
//!
//! A consumption is one Lua script, atomic on its own: concurrent requests of many instances never
//! take the same token from a bucket. A sequence of buckets goes in ordered scripts of at most
//! [`MAX_BUCKETS_PER_SCRIPT`] keys, one round trip each; each script is atomic, the sequence as a
//! whole is not. It stops at the first refusal and leaves the later buckets untouched, but the
//! tokens that earlier scripts took stay taken. The caller passes the time, so every instance
//! refills by its own clock and a test stands still. The script is the algorithm of
//! `shared_application::rate_limit::bucket`.

use std::future::Future;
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

/// The most buckets that one script call handles.
///
/// A script blocks Valkey while it runs, and the
/// buckets of a request are as many as its body can hold mutations (the GraphQL gate runs before
/// the depth and complexity limits of the schema), so a longer sequence is cut into scripts of
/// this size that run one after the other.
pub const MAX_BUCKETS_PER_SCRIPT: usize = 16;

/// Takes a token from each bucket in order, `MAX_BUCKETS_PER_SCRIPT` at a time, one script call
/// each; a script stops at the first empty bucket and so does the sequence: the chunks after the
/// refusal are not sent.
async fn consume_sequence(
    store: &ValkeyStore,
    buckets: &[(String, BucketSpec)],
    now: SystemTime,
) -> Result<Option<Rejection>, KeyValueError> {
    let now = seconds(now).to_string();
    consume_chunks(buckets, MAX_BUCKETS_PER_SCRIPT, |chunk| {
        let now = now.clone();
        async move {
            let keys: Vec<String> = chunk.iter().map(|(key, _spec)| storage_key(key)).collect();
            let arguments: Vec<String> = chunk
                .iter()
                .flat_map(|(_key, spec)| {
                    [
                        spec.max_requests.to_string(),
                        spec.interval.as_secs_f64().to_string(),
                        now.clone(),
                    ]
                })
                .collect();
            let (refused, retry_ms): (i64, i64) =
                store.run_script(&CONSUME, &keys, &arguments).await?;
            Ok(answer(refused, retry_ms))
        }
    })
    .await
}

/// Runs `script` for each chunk of `size` buckets in order and stops at the first refusal, whose
/// index is moved from the chunk to the whole sequence.
async fn consume_chunks<F, Fut>(
    buckets: &[(String, BucketSpec)],
    size: usize,
    mut script: F,
) -> Result<Option<Rejection>, KeyValueError>
where
    F: FnMut(Vec<(String, BucketSpec)>) -> Fut,
    Fut: Future<Output = Result<Option<Rejection>, KeyValueError>>,
{
    for (number, chunk) in buckets.chunks(size.max(1)).enumerate() {
        if let Some(Rejection { index, retry_after }) = script(chunk.to_vec()).await? {
            return Ok(Some(Rejection {
                index: number.saturating_mul(size.max(1)).saturating_add(index),
                retry_after,
            }));
        }
    }
    Ok(None)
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
