//! The mail records of a user over PostgreSQL.
//!
//! A `mail_deliveries` row has no user column: it carries `record_key`, the id of the user, which
//! every writer passes to `MailOutbox::append` and which the removal deletes by.
//!
//! `record_key` is `NULL` only on rows written before the column existed (migration
//! `20271221010000_mail_deliveries_record_key`; its comment, which calls `NULL` "outbox row not yet
//! written", describes the writer of that time and is superseded by this note). The migration
//! copied the key from the outbox row of the event, so a row whose outbox row had been purged by
//! then (14 days after publication) stayed `NULL`, and so did every resent confirmation, which has
//! no outbox row at all. Such a row is reached by [`REMOVE_UNKEYED`] only while its outbox row
//! exists, which is how the removal behaved before the column too (it joined the outbox);
//! no source for a backfill exists, because the recipient is only in the sealed payload, and
//! a settled delivery has its payload emptied. They end with the retention of the deliveries.

use async_trait::async_trait;
use shared_domain::Uuid;
use shared_infrastructure::persistence::UnitOfWork;
use sqlx::PgPool;
use user_domain::mail_records::{MailRecords, MailRecordsError};

/// Removes the `mail_deliveries` rows of a user.
#[derive(Debug, Clone)]
pub struct PgMailRecords {
    pool: PgPool,
}

impl PgMailRecords {
    /// The adapter over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Removes the deliveries that carry the user id; served by `mail_deliveries_record_key_idx`.
pub const REMOVE_KEYED: &str = "DELETE FROM mail_deliveries WHERE record_key = $1";

/// Removes the deliveries without a key (rows of before the column) whose outbox row names the user.
///
/// It starts from the rows of `mail_deliveries_unkeyed_event_idx` (those without a key) and reaches
/// the outbox row by its unique key, so it never scans the outbox.
pub const REMOVE_UNKEYED: &str = "DELETE FROM mail_deliveries AS delivery USING outbox_messages AS event \
     WHERE delivery.record_key IS NULL \
       AND event.id = delivery.event_id \
       AND event.event_type = delivery.event_type \
       AND event.record_key = $1";

#[async_trait]
impl MailRecords for PgMailRecords {
    async fn remove_for_user(&self, user_id: Uuid) -> Result<u64, MailRecordsError> {
        let key = user_id.to_string();
        let failed = |error: sqlx::Error| {
            tracing::warn!(error = %error, "the mail records of a user could not be removed");
            MailRecordsError
        };
        // One transaction: when the second statement fails nothing is removed, as the port says.
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(failed)?;
        let mut removed: u64 = 0;
        for statement in [REMOVE_KEYED, REMOVE_UNKEYED] {
            let done = sqlx::query(statement)
                .bind(&key)
                .execute(work.connection())
                .await
                .map(|done| done.rows_affected())
                .map_err(failed)?;
            removed = removed.saturating_add(done);
        }
        work.commit().await.map_err(failed)?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
