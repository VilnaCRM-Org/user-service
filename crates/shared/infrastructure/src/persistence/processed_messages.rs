//! The log of the processed messages over PostgreSQL.
//!
//! `claim` is one statement: it inserts the row, or takes over a row whose lease ran out or whose
//! retention ended. Nothing here needs session state, so a pooler in transaction mode is safe.

use std::time::Duration;

use async_trait::async_trait;
use shared_domain::port::consumption::{Claim, MessageKey, ProcessedMessages, ProcessedStoreError};
use shared_domain::value_object::uuid::Uuid;
use sqlx::PgPool;

/// Takes the message: a new row, or one whose lease ran out or whose retention ended.
const TAKE: &str = "\
    INSERT INTO processed_messages \
        (event_id, event_type, status, claim_token, lease_expires_at, expires_at) \
    VALUES ($1, $2, 'processing', gen_random_uuid(), now() + make_interval(secs => $3), \
            now() + make_interval(secs => $4)) \
    ON CONFLICT (event_id, event_type) DO UPDATE \
    SET status = 'processing', claim_token = excluded.claim_token, \
        lease_expires_at = excluded.lease_expires_at, \
        expires_at = excluded.expires_at \
    WHERE (processed_messages.status = 'processing' AND processed_messages.lease_expires_at <= now()) \
       OR (processed_messages.status = 'done' AND processed_messages.expires_at <= now()) \
    RETURNING claim_token";

const HOLDER: &str =
    "SELECT status FROM processed_messages WHERE event_id = $1 AND event_type = $2";

const APPLIED: &str = "\
    SELECT EXISTS (SELECT 1 FROM processed_messages \
        WHERE event_id = $1 AND event_type = $2 AND status = 'done' AND expires_at > now())";

const FINISH: &str = "\
    UPDATE processed_messages SET status = 'done', lease_expires_at = now(), \
        expires_at = now() + make_interval(secs => $3) \
    WHERE event_id = $1 AND event_type = $2 AND claim_token = $4";

const GIVE_BACK: &str = "\
    DELETE FROM processed_messages \
    WHERE event_id = $1 AND event_type = $2 AND status = 'processing' AND claim_token = $3";

/// The entries whose memory ended, the oldest first; two consumers do not wait for each other.
const PURGE_EXPIRED: &str = "\
    DELETE FROM processed_messages WHERE (event_id, event_type) IN ( \
        SELECT event_id, event_type FROM processed_messages WHERE expires_at < now() \
        ORDER BY expires_at LIMIT $1 FOR UPDATE SKIP LOCKED)";

/// How long a message is leased and remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessedWindow {
    /// How long a claimed message belongs to its worker before another one may take it.
    pub lease: Duration,
    /// How long an applied message is remembered.
    pub retention: Duration,
}

/// The log of the processed messages in the table `processed_messages`, timed by the database.
#[derive(Debug, Clone)]
pub struct PgProcessedMessages {
    pool: PgPool,
    window: ProcessedWindow,
}

impl PgProcessedMessages {
    /// The log over `pool` with `window`.
    #[must_use]
    pub const fn new(pool: PgPool, window: ProcessedWindow) -> Self {
        Self { pool, window }
    }

    /// Deletes at most `limit` entries whose retention ended and returns their number. The index
    /// on `expires_at` serves the search.
    ///
    /// # Errors
    ///
    /// The error of the database.
    pub async fn purge_expired(&self, limit: u32) -> Result<u64, sqlx::Error> {
        let done = sqlx::query(PURGE_EXPIRED)
            .bind(i64::from(limit))
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }

    async fn take(&self, key: &MessageKey) -> Result<Claim, sqlx::Error> {
        let claimed: Option<uuid::Uuid> = sqlx::query_scalar(TAKE)
            .bind(key.event_id.as_uuid())
            .bind(&key.event_type)
            .bind(self.window.lease.as_secs_f64())
            .bind(self.window.retention.as_secs_f64())
            .fetch_optional(&self.pool)
            .await?;
        match claimed {
            Some(token) => Ok(Claim::Started(Uuid::from_uuid(token))),
            None => self.holder(key).await,
        }
    }

    /// Why a claim was refused: the status of the row that is there.
    async fn holder(&self, key: &MessageKey) -> Result<Claim, sqlx::Error> {
        let status: Option<String> = sqlx::query_scalar(HOLDER)
            .bind(key.event_id.as_uuid())
            .bind(&key.event_type)
            .fetch_optional(&self.pool)
            .await?;
        Ok(match status.as_deref() {
            Some("done") => Claim::Duplicate,
            _ => Claim::InFlight,
        })
    }

    async fn is_done(&self, key: &MessageKey) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(APPLIED)
            .bind(key.event_id.as_uuid())
            .bind(&key.event_type)
            .fetch_one(&self.pool)
            .await
    }

    async fn finish(&self, key: &MessageKey, claim: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(FINISH)
            .bind(key.event_id.as_uuid())
            .bind(&key.event_type)
            .bind(self.window.retention.as_secs_f64())
            .bind(claim.as_uuid())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn give_back(&self, key: &MessageKey, claim: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(GIVE_BACK)
            .bind(key.event_id.as_uuid())
            .bind(&key.event_type)
            .bind(claim.as_uuid())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn store_failed(error: &sqlx::Error) -> ProcessedStoreError {
    tracing::warn!(error = %error, "the log of the processed messages failed");
    ProcessedStoreError
}

#[async_trait]
impl ProcessedMessages for PgProcessedMessages {
    async fn claim(&self, key: &MessageKey) -> Result<Claim, ProcessedStoreError> {
        self.take(key).await.map_err(|error| store_failed(&error))
    }

    async fn complete(&self, key: &MessageKey, claim: Uuid) -> Result<(), ProcessedStoreError> {
        self.finish(key, claim)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn applied(&self, key: &MessageKey) -> Result<bool, ProcessedStoreError> {
        self.is_done(key)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn release(&self, key: &MessageKey, claim: Uuid) -> Result<(), ProcessedStoreError> {
        self.give_back(key, claim)
            .await
            .map_err(|error| store_failed(&error))
    }
}
