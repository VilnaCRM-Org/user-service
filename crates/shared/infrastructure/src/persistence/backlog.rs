//! The backlog of the outbox and of the mail deliveries and the sign-up mails of the day, read with
//! four plain queries.
//!
//! Every query is a plain statement on the pool, so it is safe behind `PgBouncer` in transaction
//! mode. The unpublished outbox rows are read through `outbox_messages_pending_idx` and the pending
//! mail deliveries through `mail_deliveries_due_idx`, both partial indexes. No index covers the
//! failed deliveries: that count reads the table, which holds the deliveries of the retention only.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::sampling::{Backlog, BacklogProbe, BacklogUnavailable};
use sqlx::PgPool;
use time::OffsetDateTime;

/// How many outbox rows wait, and since when.
const OUTBOX: &str =
    "SELECT count(*), min(occurred_at) FROM outbox_messages WHERE published_at IS NULL";
/// How many mail deliveries wait for their attempt.
const MAIL_PENDING: &str = "SELECT count(*) FROM mail_deliveries WHERE status = 'pending'";
/// How many mail deliveries failed.
const MAIL_FAILED: &str = "SELECT count(*) FROM mail_deliveries WHERE status = 'failed'";
/// The sign-up mails of one day; a day without one has no row.
const SIGNUP_MAILS: &str = "SELECT ordered FROM signup_mail_days WHERE day = $1";

/// The backlog probe over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgBacklogProbe {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgBacklogProbe {
    /// A probe of the tables behind `pool`; the age of the oldest outbox row is measured by
    /// `clock`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    async fn read(&self) -> Result<Backlog, sqlx::Error> {
        let (outbox, oldest): (i64, Option<OffsetDateTime>) =
            sqlx::query_as(OUTBOX).fetch_one(&self.pool).await?;
        let pending: i64 = sqlx::query_scalar(MAIL_PENDING)
            .fetch_one(&self.pool)
            .await?;
        let failed: i64 = sqlx::query_scalar(MAIL_FAILED)
            .fetch_one(&self.pool)
            .await?;
        let signup_mails: Option<i32> = sqlx::query_scalar(SIGNUP_MAILS)
            .bind(OffsetDateTime::from(self.clock.now()).date())
            .fetch_optional(&self.pool)
            .await?;
        Ok(Backlog {
            outbox_pending: count(outbox),
            outbox_oldest_age: self.age(oldest),
            mail_pending: count(pending),
            mail_failed: count(failed),
            signup_mails_today: count(signup_mails.map_or(0, i64::from)),
        })
    }

    /// Time from `oldest` until now; zero when the clock stands before it.
    fn age(&self, oldest: Option<OffsetDateTime>) -> Duration {
        oldest.map_or(Duration::ZERO, |oldest| {
            self.clock
                .now()
                .duration_since(SystemTime::from(oldest))
                .unwrap_or_default()
        })
    }
}

fn unavailable(error: &sqlx::Error) -> BacklogUnavailable {
    tracing::warn!(error = %error, "the backlog query failed");
    BacklogUnavailable
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

#[async_trait]
impl BacklogProbe for PgBacklogProbe {
    async fn backlog(&self) -> Result<Backlog, BacklogUnavailable> {
        self.read().await.map_err(|error| unavailable(&error))
    }
}
