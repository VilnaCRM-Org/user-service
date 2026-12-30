//! The buckets, counters, locks and states in PostgreSQL.
//!
//! The tables are `UNLOGGED`: a write waits neither for the disk nor for a standby server, and a
//! crash or a failover empties them, as a restart empties a Valkey that keeps nothing. A key is the
//! SHA-256 of the key of the port, so no address, e-mail or state rests there in the clear.
//!
//! Every operation is one statement, but the counted failure, which is one short transaction. The
//! store has a small pool of its own with short timeouts, see [`standby_settings`]: it can neither
//! take a connection from the other queries of the process nor wait long.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest as _, Sha256};
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use sqlx::{PgConnection, PgPool};
use tokio::time::Instant;

use super::standby::StandbyStore;
use crate::persistence::PostgresSettings;

/// The most connections of the pool of the store. All writes to one bucket wait for each other, so
/// more connections would only wait longer.
pub const MAX_CONNECTIONS: u32 = 4;

/// The longest wait for a connection, for a statement and for a row that another request holds.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(1);
const STATEMENT_TIMEOUT: Duration = Duration::from_millis(500);
const LOCK_TIMEOUT: Duration = Duration::from_millis(250);

/// The `Retry-After` hint when the database does not answer either.
const RETRY_AFTER: Duration = Duration::from_secs(1);

/// The settings of the pool of the store: the database of `settings` with few connections, opened on
/// demand, and short timeouts.
#[must_use]
pub fn standby_settings(settings: &PostgresSettings) -> PostgresSettings {
    PostgresSettings {
        max_connections: MAX_CONNECTIONS,
        min_connections: 0,
        acquire_timeout: ACQUIRE_TIMEOUT,
        statement_timeout: STATEMENT_TIMEOUT,
        lock_timeout: LOCK_TIMEOUT,
        ..settings.clone()
    }
}

/// The tokens that the bucket `b` holds at `$4`: `$2` is the capacity and `$3` the interval.
macro_rules! refilled {
    () => {
        "LEAST($2, b.tokens + GREATEST($4 - b.counted_at, 0) * $2 / $3)"
    };
}

/// Takes a token: the algorithm of `shared_application::rate_limit::bucket` in one statement.
const CONSUME: &str = concat!(
    "INSERT INTO fallback_buckets AS b (key, tokens, counted_at, accepted, expires_at) ",
    "VALUES ($1, $2 - 1, $4, TRUE, to_timestamp($4 + $3)) ",
    "ON CONFLICT (key) DO UPDATE SET ",
    "tokens = ",
    refilled!(),
    " - CASE WHEN ",
    refilled!(),
    " >= 1 THEN 1 ELSE 0 END, ",
    "accepted = ",
    refilled!(),
    " >= 1, ",
    "counted_at = GREATEST(b.counted_at, $4), ",
    "expires_at = to_timestamp(GREATEST(b.counted_at, $4) + $3) ",
    "RETURNING tokens, accepted"
);

/// Adds one to a counter; a counter that has expired starts over.
const COUNT: &str = "INSERT INTO fallback_entries AS e (key, value, expires_at) \
     VALUES ($1, '1', now() + $2 * INTERVAL '1 millisecond') \
     ON CONFLICT (key) DO UPDATE SET \
     value = CASE WHEN e.expires_at > now() THEN (e.value::bigint + 1)::text ELSE '1' END, \
     expires_at = CASE WHEN e.expires_at > now() THEN e.expires_at ELSE excluded.expires_at END \
     RETURNING value::bigint, (EXTRACT(EPOCH FROM expires_at - now()) * 1000)::bigint";

const SET: &str = "INSERT INTO fallback_entries (key, value, expires_at) \
     VALUES ($1, $2, now() + $3 * INTERVAL '1 millisecond') \
     ON CONFLICT (key) DO UPDATE SET value = excluded.value, expires_at = excluded.expires_at";

const SET_IF_ABSENT: &str = "INSERT INTO fallback_entries AS e (key, value, expires_at) \
     VALUES ($1, $2, now() + $3 * INTERVAL '1 millisecond') \
     ON CONFLICT (key) DO UPDATE SET value = excluded.value, expires_at = excluded.expires_at \
     WHERE e.expires_at <= now()";

const GET: &str = "SELECT value FROM fallback_entries WHERE key = $1 AND expires_at > now()";

const EXPIRES_IN: &str = "SELECT (EXTRACT(EPOCH FROM expires_at - now()) * 1000)::bigint \
     FROM fallback_entries WHERE key = $1 AND expires_at > now()";

const TAKE: &str =
    "DELETE FROM fallback_entries WHERE key = $1 AND expires_at > now() RETURNING value";

const DELETE: &str = "DELETE FROM fallback_entries WHERE key = ANY($1) AND expires_at > now()";

const DELETE_VALUE: &str =
    "DELETE FROM fallback_entries WHERE key = $1 AND value = $2 AND expires_at > now()";

/// The shortest time between two log lines about a database that fails: every counted request would
/// write one otherwise, and the metrics count them already.
const LOG_INTERVAL: Duration = Duration::from_secs(10);

/// The standby of Valkey over a pool of [`standby_settings`].
#[derive(Debug, Clone)]
pub struct PgFallbackStore {
    pool: PgPool,
    logged: Arc<Mutex<Option<Instant>>>,
}

impl PgFallbackStore {
    /// The store over `pool`.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            logged: Arc::default(),
        }
    }

    /// The answer of a use: the reason of a failure goes to the log, without a key.
    fn answer<T>(&self, answer: Result<T, sqlx::Error>) -> Result<T, KeyValueError> {
        answer.map_err(|error| {
            if self.may_log() {
                log_failure(&error);
            }
            KeyValueError::Unavailable {
                retry_after: RETRY_AFTER,
            }
        })
    }

    fn may_log(&self) -> bool {
        let mut logged = self.logged.lock().unwrap_or_else(PoisonError::into_inner);
        let due = logged.is_none_or(|last| last.elapsed() >= LOG_INTERVAL);
        if due {
            *logged = Some(Instant::now());
        }
        due
    }

    async fn token(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, sqlx::Error> {
        let capacity = f64::from(spec.max_requests);
        let interval = spec.interval.as_secs_f64();
        let (tokens, accepted): (f64, bool) = sqlx::query_as(CONSUME)
            .bind(hashed(key))
            .bind(capacity)
            .bind(interval)
            .bind(seconds(now))
            .fetch_one(&self.pool)
            .await?;
        if accepted {
            return Ok(Consumption::Accepted);
        }
        let wait = (1.0 - tokens) * interval / capacity;
        Ok(Consumption::Rejected {
            retry_after: milliseconds_up(wait),
        })
    }

    /// The count and the lock in one transaction. The count comes first: its row lock makes the
    /// failures of one counter wait for each other, so the read of the lock after it sees what the
    /// failure before did. A failure that finds the lock standing counts nothing.
    async fn failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let (count, _left) = counted(&mut transaction, counter, limits.window).await?;
        if value(&mut transaction, lock).await?.is_some() {
            transaction.rollback().await?;
            return Ok(true);
        }
        let locks = count >= limits.max_attempts;
        if locks {
            locked(&mut transaction, counter, lock, limits.lock_ttl).await?;
        }
        transaction.commit().await?;
        Ok(locks)
    }

    async fn window(&self, key: &str, window: Duration) -> Result<Window, sqlx::Error> {
        let mut connection = self.pool.acquire().await?;
        let (count, left) = counted(&mut connection, key, window).await?;
        Ok(Window {
            count,
            expires_in: left,
        })
    }

    async fn write(&self, key: &str, text: &str, ttl: Duration) -> Result<(), sqlx::Error> {
        let mut connection = self.pool.acquire().await?;
        stored(&mut connection, key, text, ttl).await
    }

    async fn write_if_absent(
        &self,
        key: &str,
        text: &str,
        ttl: Duration,
    ) -> Result<bool, sqlx::Error> {
        let written = sqlx::query(SET_IF_ABSENT)
            .bind(hashed(key))
            .bind(text)
            .bind(millis(ttl))
            .execute(&self.pool)
            .await?;
        Ok(written.rows_affected() > 0)
    }

    async fn read(&self, key: &str) -> Result<Option<String>, sqlx::Error> {
        let mut connection = self.pool.acquire().await?;
        value(&mut connection, key).await
    }

    async fn left(&self, key: &str) -> Result<Option<Duration>, sqlx::Error> {
        let left: Option<i64> = sqlx::query_scalar(EXPIRES_IN)
            .bind(hashed(key))
            .fetch_optional(&self.pool)
            .await?;
        Ok(left.map(from_millis))
    }

    async fn take(&self, key: &str) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar(TAKE)
            .bind(hashed(key))
            .fetch_optional(&self.pool)
            .await
    }

    async fn remove(&self, keys: &[String]) -> Result<u64, sqlx::Error> {
        let keys: Vec<Vec<u8>> = keys.iter().map(|key| hashed(key)).collect();
        let removed = sqlx::query(DELETE).bind(keys).execute(&self.pool).await?;
        Ok(removed.rows_affected())
    }

    async fn remove_value(&self, key: &str, text: &str) -> Result<bool, sqlx::Error> {
        let removed = sqlx::query(DELETE_VALUE)
            .bind(hashed(key))
            .bind(text)
            .execute(&self.pool)
            .await?;
        Ok(removed.rows_affected() > 0)
    }
}

async fn counted(
    connection: &mut PgConnection,
    key: &str,
    window: Duration,
) -> Result<(u64, Duration), sqlx::Error> {
    let (count, left): (i64, i64) = sqlx::query_as(COUNT)
        .bind(hashed(key))
        .bind(millis(window))
        .fetch_one(connection)
        .await?;
    Ok((u64::try_from(count).unwrap_or_default(), from_millis(left)))
}

async fn stored(
    connection: &mut PgConnection,
    key: &str,
    text: &str,
    ttl: Duration,
) -> Result<(), sqlx::Error> {
    sqlx::query(SET)
        .bind(hashed(key))
        .bind(text)
        .bind(millis(ttl))
        .execute(connection)
        .await
        .map(drop)
}

/// Sets the lock and forgets the count that led to it.
async fn locked(
    connection: &mut PgConnection,
    counter: &str,
    lock: &str,
    ttl: Duration,
) -> Result<(), sqlx::Error> {
    stored(connection, lock, "1", ttl).await?;
    sqlx::query(DELETE)
        .bind([hashed(counter)])
        .execute(connection)
        .await
        .map(drop)
}

async fn value(connection: &mut PgConnection, key: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(GET)
        .bind(hashed(key))
        .fetch_optional(connection)
        .await
}

fn hashed(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

/// `time` in seconds since the epoch; a time before the epoch is the epoch.
fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// `seconds` rounded up to a whole millisecond.
fn milliseconds_up(seconds: f64) -> Duration {
    Duration::try_from_secs_f64((seconds * 1000.0).ceil() / 1000.0).unwrap_or(Duration::MAX)
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn from_millis(milliseconds: i64) -> Duration {
    Duration::from_millis(u64::try_from(milliseconds).unwrap_or_default())
}

fn log_failure(error: &sqlx::Error) {
    tracing::error!(%error, "the standby of valkey failed");
}

#[async_trait::async_trait]
impl TokenBucketStore for PgFallbackStore {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.answer(self.token(key, spec, now).await)
    }
}

#[async_trait::async_trait]
impl KeyValueStore for PgFallbackStore {
    async fn increment_with_window(
        &self,
        key: &str,
        window: Duration,
    ) -> Result<Window, KeyValueError> {
        self.answer(self.window(key, window).await)
    }

    async fn set_if_absent(
        &self,
        key: &str,
        value: &str,
        ttl: Duration,
    ) -> Result<bool, KeyValueError> {
        self.answer(self.write_if_absent(key, value, ttl).await)
    }

    async fn get(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.answer(self.read(key).await)
    }

    async fn expires_in(&self, key: &str) -> Result<Option<Duration>, KeyValueError> {
        self.answer(self.left(key).await)
    }

    async fn set(&self, key: &str, value: &str, ttl: Duration) -> Result<(), KeyValueError> {
        self.answer(self.write(key, value, ttl).await)
    }

    async fn get_and_delete(&self, key: &str) -> Result<Option<String>, KeyValueError> {
        self.answer(self.take(key).await)
    }

    async fn count_failure(
        &self,
        counter: &str,
        lock: &str,
        limits: FailureLimits,
    ) -> Result<bool, KeyValueError> {
        self.answer(self.failure(counter, lock, limits).await)
    }

    async fn delete(&self, key: &str) -> Result<bool, KeyValueError> {
        Ok(self.answer(self.remove(&[key.to_owned()]).await)? > 0)
    }

    async fn delete_many(&self, keys: &[String]) -> Result<u64, KeyValueError> {
        self.answer(self.remove(keys).await)
    }
}

#[async_trait::async_trait]
impl StandbyStore for PgFallbackStore {
    async fn delete_value(&self, key: &str, value: &str) -> Result<bool, KeyValueError> {
        self.answer(self.remove_value(key, value).await)
    }
}

#[cfg(test)]
mod tests;
