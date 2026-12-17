//! The reaper of the tables of the user context and of the shared tables with a time to live.
//!
//! Every read rejects an expired row by its own predicate, so the reaper is housekeeping and
//! correctness never depends on it. One table is cleared in bounded batches: each batch is one
//! `DELETE` statement over the rows that a locking `SELECT ... SKIP LOCKED` picked by `ctid`, so it
//! is its own short transaction, never waits for a row a writer holds and needs no session state
//! (`make pooler-safety`). A batch that deleted fewer rows than its size ends the table.
//!
//! The windows follow the PHP service: the Mongo TTL indexes of `pending_two_factor`,
//! `passkey_challenges` and `processed_messages` removed a row at its `expires_at` (here the first
//! two keep an hour of grace, as ADR US-ADR-5 of the migration decided); PHP never removed the
//! other rows, so their windows are those of the migration design.

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;

/// A table with the rule that says which of its rows are past their window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// The table.
    pub table: &'static str,
    /// The statement of one batch: `$1` is the cut-off instant and `$2` the batch size.
    pub statement: &'static str,
    /// How long before `--before` the instant of the column must lie: the cut-off is `before`
    /// minus this window.
    pub window: Duration,
}

/// The grace of a pending step or a passkey challenge after its expiry.
pub const STEP_GRACE: Duration = Duration::from_hours(1);

/// How long a spent recovery code and a settled mail delivery are kept.
pub const SETTLED_RETENTION: Duration = Duration::from_hours(24 * 30);

/// The windows that the deployment configures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// How long a published outbox row is kept.
    pub outbox_published: Duration,
}

/// The outcome of one table: its name and how many rows were deleted, or the failure.
pub type Outcome = (&'static str, Result<u64, sqlx::Error>);

/// The statement of one batch over `$table`: it deletes the rows that a locking `SELECT` over
/// `$predicate` picked by `ctid`, `$1` being the cut-off and `$2` the batch size.
macro_rules! batch {
    ($table:literal, $predicate:literal) => {
        Rule {
            table: $table,
            statement: concat!(
                "DELETE FROM ",
                $table,
                " WHERE ctid = ANY(ARRAY(SELECT ctid FROM ",
                $table,
                " WHERE ",
                $predicate,
                " LIMIT $2 FOR UPDATE SKIP LOCKED))"
            ),
            window: Duration::ZERO,
        }
    };
    ($table:literal, $predicate:literal, $window:expr) => {
        Rule {
            window: $window,
            ..batch!($table, $predicate)
        }
    };
}

/// The tables that the reaper clears, in the order it clears them.
#[must_use]
pub const fn rules(retention: Retention) -> [Rule; 11] {
    [
        batch!("auth_refresh_tokens", "expires_at < $1"),
        batch!("auth_sessions", "expires_at < $1"),
        batch!("pending_two_factor", "expires_at < $1", STEP_GRACE),
        batch!("password_reset_tokens", "expires_at < $1"),
        batch!("email_change_requests", "expires_at < $1"),
        batch!("confirmation_tokens", "expires_at < $1"),
        batch!("passkey_challenges", "expires_at < $1", STEP_GRACE),
        batch!("recovery_codes", "used_at < $1", SETTLED_RETENTION),
        batch!(
            "mail_deliveries",
            "status IN ('sent', 'skipped', 'failed') AND settled_at < $1",
            SETTLED_RETENTION
        ),
        batch!(
            "outbox_messages",
            "published_at < $1",
            retention.outbox_published
        ),
        batch!("processed_messages", "expires_at < $1"),
    ]
}

/// The cut-off of a rule: `before` minus its window, never earlier than the Unix epoch.
#[must_use]
pub fn cutoff(before: OffsetDateTime, window: Duration) -> OffsetDateTime {
    time::Duration::try_from(window)
        .ok()
        .and_then(|span| before.checked_sub(span))
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// Deletes in batches of `batch` rows what `statement` selects and returns how many rows went.
async fn sweep(
    pool: &PgPool,
    statement: &'static str,
    cutoff: OffsetDateTime,
    batch: u32,
) -> Result<u64, sqlx::Error> {
    let mut total = 0_u64;
    loop {
        let deleted = sqlx::query(statement)
            .bind(cutoff)
            .bind(i64::from(batch))
            .execute(pool)
            .await?
            .rows_affected();
        total = total.saturating_add(deleted);
        if deleted < u64::from(batch) {
            return Ok(total);
        }
    }
}

/// The reaper over the pool.
#[derive(Debug, Clone)]
pub struct PgReaper {
    pool: PgPool,
    retention: Retention,
    batch: u32,
}

impl PgReaper {
    /// The reaper that deletes `batch` rows per statement.
    #[must_use]
    pub const fn new(pool: PgPool, retention: Retention, batch: u32) -> Self {
        Self {
            pool,
            retention,
            batch,
        }
    }

    /// Clears every table of the rules of rows that ended before `before` (and their window), one
    /// outcome per table. A table that fails does not stop the others.
    pub async fn reap(&self, before: OffsetDateTime) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for rule in rules(self.retention) {
            let cleared = sweep(
                &self.pool,
                rule.statement,
                cutoff(before, rule.window),
                self.batch,
            )
            .await;
            outcomes.push((rule.table, cleared));
        }
        outcomes
    }
}

#[cfg(test)]
mod tests;
