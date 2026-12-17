//! The log of the processed messages over PostgreSQL.
//!
//! `claim` is one statement: it inserts the row, or takes over a row whose lease ran out or whose
//! retention ended. Nothing here needs session state, so a pooler in transaction mode is safe.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::consumption::{Claim, MessageKey, ProcessedMessages, ProcessedStoreError};
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;

/// How long a message is leased and remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessedWindow {
    /// How long a claimed message belongs to its worker before another one may take it.
    pub lease: Duration,
    /// How long an applied message is remembered.
    pub retention: Duration,
}

/// The log of the processed messages in the table `processed_messages`.
#[derive(Debug, Clone)]
pub struct PgProcessedMessages {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    window: ProcessedWindow,
}

impl PgProcessedMessages {
    /// The log over `pool`, timed by `clock`, with `window`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>, window: ProcessedWindow) -> Self {
        Self {
            pool,
            clock,
            window,
        }
    }

    /// The instant `span` after now, or the largest instant when the sum does not exist.
    fn after(now: OffsetDateTime, span: Duration) -> OffsetDateTime {
        now.checked_add(time::Duration::try_from(span).unwrap_or(time::Duration::MAX))
            .unwrap_or(OffsetDateTime::new_utc(
                time::Date::MAX,
                time::Time::MIDNIGHT,
            ))
    }

    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::from(self.clock.now())
    }

    async fn take(&self, key: &MessageKey) -> Result<Claim, sqlx::Error> {
        let now = self.now();
        let taken = sqlx::query(
            "INSERT INTO processed_messages (event_id, event_type, status, lease_expires_at, expires_at) \
             VALUES ($1, $2, 'processing', $3, $4) \
             ON CONFLICT (event_id, event_type) DO UPDATE \
             SET status = 'processing', lease_expires_at = $3, expires_at = $4 \
             WHERE (processed_messages.status = 'processing' AND processed_messages.lease_expires_at <= $5) \
                OR (processed_messages.status = 'done' AND processed_messages.expires_at <= $5)",
        )
        .bind(key.event_id.as_uuid())
        .bind(&key.event_type)
        .bind(Self::after(now, self.window.lease))
        .bind(Self::after(now, self.window.retention))
        .bind(now)
        .execute(&self.pool)
        .await?;
        if taken.rows_affected() > 0 {
            return Ok(Claim::Started);
        }
        self.holder(key).await
    }

    /// Why a claim was refused: the status of the row that is there.
    async fn holder(&self, key: &MessageKey) -> Result<Claim, sqlx::Error> {
        let row = sqlx::query(
            "SELECT status FROM processed_messages WHERE event_id = $1 AND event_type = $2",
        )
        .bind(key.event_id.as_uuid())
        .bind(&key.event_type)
        .fetch_optional(&self.pool)
        .await?;
        let status: Option<String> = row.map(|row| row.try_get("status")).transpose()?;
        Ok(match status.as_deref() {
            Some("done") => Claim::Duplicate,
            _ => Claim::InFlight,
        })
    }

    async fn finish(&self, key: &MessageKey) -> Result<(), sqlx::Error> {
        let now = self.now();
        sqlx::query(
            "UPDATE processed_messages SET status = 'done', lease_expires_at = $3, expires_at = $4 \
             WHERE event_id = $1 AND event_type = $2",
        )
        .bind(key.event_id.as_uuid())
        .bind(&key.event_type)
        .bind(now)
        .bind(Self::after(now, self.window.retention))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn give_back(&self, key: &MessageKey) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM processed_messages \
             WHERE event_id = $1 AND event_type = $2 AND status = 'processing'",
        )
        .bind(key.event_id.as_uuid())
        .bind(&key.event_type)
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

    async fn complete(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.finish(key).await.map_err(|error| store_failed(&error))
    }

    async fn release(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.give_back(key)
            .await
            .map_err(|error| store_failed(&error))
    }
}

#[cfg(test)]
mod tests;
