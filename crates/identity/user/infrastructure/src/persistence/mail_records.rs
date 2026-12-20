//! The mail records of a user over PostgreSQL.
//!
//! A `mail_deliveries` row has no user column: it is keyed by the event that caused the mail, and
//! the outbox row of that event is keyed by the user id. A delivery copies that key into `record_key`
//! when it is written, and the removal deletes by it; a delivery written before its outbox row has no
//! key and is found through the outbox row by its unique key.

use async_trait::async_trait;
use shared_domain::Uuid;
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

/// Removes the deliveries without a key whose outbox row names the user.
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
        let mut removed: u64 = 0;
        for statement in [REMOVE_KEYED, REMOVE_UNKEYED] {
            let done = sqlx::query(statement)
                .bind(&key)
                .execute(&self.pool)
                .await
                .map(|done| done.rows_affected())
                .map_err(|error| {
                    tracing::warn!(error = %error, "the mail records of a user could not be removed");
                    MailRecordsError
                })?;
            removed = removed.saturating_add(done);
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
