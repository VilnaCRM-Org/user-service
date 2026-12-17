//! The token-bucket algorithm of the limiters, as a pure function of the stored state.
//!
//! A bucket holds up to `max_requests` tokens and refills continuously, `max_requests` tokens per
//! `interval`. It is the algorithm of the Lua script of the Valkey adapter; this is the reference
//! the script is tested against and the one the in-memory store runs.
//!
//! Times are seconds since the epoch as `f64`: the script keeps them as Lua numbers too.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_domain::port::rate_limit::{BucketSpec, Consumption};

/// What a bucket stores: the tokens it holds and the time it was last refilled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bucket {
    /// The tokens held; fractions are tokens on their way.
    pub tokens: f64,
    /// When the tokens were last counted, in seconds since the epoch.
    pub updated: f64,
}

/// `time` as seconds since the epoch; a time before the epoch is the epoch.
#[must_use]
pub fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// Takes one token from `bucket` (a full one when there is none yet) at `now`.
///
/// The bucket refills by the time that passed, up to its capacity, and a token is taken when at
/// least one is there. A refused request takes nothing. A clock that went back does not move the
/// stored time back, so no time is counted twice.
#[must_use]
pub fn consume(bucket: Option<Bucket>, spec: BucketSpec, now: f64) -> (Bucket, Consumption) {
    let capacity = f64::from(spec.max_requests);
    let interval = spec.interval.as_secs_f64();
    let held = bucket.map_or(
        Bucket {
            tokens: capacity,
            updated: now,
        },
        |stored| Bucket {
            tokens: refilled(stored, capacity, interval, now),
            updated: stored.updated.max(now),
        },
    );
    if held.tokens >= 1.0 {
        let tokens = held.tokens - 1.0;
        return (Bucket { tokens, ..held }, Consumption::Accepted);
    }
    let wait = (1.0 - held.tokens) * interval / capacity;
    (
        held,
        Consumption::Rejected {
            retry_after: milliseconds_up(wait),
        },
    )
}

fn refilled(stored: Bucket, capacity: f64, interval: f64, now: f64) -> f64 {
    let elapsed = (now - stored.updated).max(0.0);
    (stored.tokens + elapsed * capacity / interval).min(capacity)
}

/// `seconds` rounded up to a whole millisecond.
fn milliseconds_up(seconds: f64) -> Duration {
    Duration::try_from_secs_f64((seconds * 1000.0).ceil() / 1000.0).unwrap_or(Duration::MAX)
}

#[cfg(test)]
mod tests;
