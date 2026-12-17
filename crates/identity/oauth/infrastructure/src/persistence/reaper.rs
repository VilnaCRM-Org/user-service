//! The reaper of the OAuth tables: the access tokens, the refresh tokens and the authorization
//! codes whose `expiry` has passed.
//!
//! It does what the clear-expired command of the PHP bundle does (`expiry < now`, in the order of
//! the bundle: access tokens, refresh tokens, authorization codes) but in bounded batches: each
//! batch is one `DELETE` statement over the rows that a locking `SELECT ... SKIP LOCKED` picked by
//! `ctid`, so it is a short transaction of its own and needs no session state (`make
//! pooler-safety`). A refresh token whose access token goes keeps its row and gets a null
//! reference to it: the foreign key is `ON DELETE SET NULL`.

use sqlx::PgPool;
use time::OffsetDateTime;

/// A table of the OAuth context that expires, with the statement of one batch: `$1` is the
/// cut-off and `$2` the batch size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table {
    /// The table.
    pub name: &'static str,
    /// The statement of one batch.
    pub statement: &'static str,
}

/// The statement of one batch over `$table`.
macro_rules! batch {
    ($table:literal) => {
        Table {
            name: $table,
            statement: concat!(
                "DELETE FROM ",
                $table,
                " WHERE ctid = ANY(ARRAY(SELECT ctid FROM ",
                $table,
                " WHERE expiry < $1 LIMIT $2 FOR UPDATE SKIP LOCKED))"
            ),
        }
    };
}

/// The tables of the OAuth context that expire, in the order of the bundle command.
pub const TABLES: [Table; 3] = [
    batch!("oauth2_access_tokens"),
    batch!("oauth2_refresh_tokens"),
    batch!("oauth2_authorization_codes"),
];

/// The outcome of one table: its name and how many rows were deleted, or the failure.
pub type Outcome = (&'static str, Result<u64, sqlx::Error>);

/// The reaper over the pool.
#[derive(Debug, Clone)]
pub struct PgOAuthReaper {
    pool: PgPool,
    batch: u32,
}

impl PgOAuthReaper {
    /// The reaper that deletes `batch` rows per statement.
    #[must_use]
    pub const fn new(pool: PgPool, batch: u32) -> Self {
        Self { pool, batch }
    }

    /// Deletes in batches what expired before `before` and returns how many rows went.
    async fn sweep(
        &self,
        statement: &'static str,
        before: OffsetDateTime,
    ) -> Result<u64, sqlx::Error> {
        let mut total = 0_u64;
        loop {
            let deleted = sqlx::query(statement)
                .bind(before)
                .bind(i64::from(self.batch))
                .execute(&self.pool)
                .await?
                .rows_affected();
            total = total.saturating_add(deleted);
            if deleted < u64::from(self.batch) {
                return Ok(total);
            }
        }
    }

    /// Clears the tokens and codes that expired before `before`, one outcome per table. A table
    /// that fails does not stop the others.
    pub async fn reap(&self, before: OffsetDateTime) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for table in TABLES {
            outcomes.push((table.name, self.sweep(table.statement, before).await));
        }
        outcomes
    }
}

#[cfg(test)]
mod tests;
