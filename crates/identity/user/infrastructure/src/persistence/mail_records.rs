//! The mail records of a user over PostgreSQL.
//!
//! A `mail_deliveries` row has no user column: it is keyed by the event that caused the mail, and
//! the outbox row of that event is keyed by the user id. One statement joins the two.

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

#[async_trait]
impl MailRecords for PgMailRecords {
    async fn remove_for_user(&self, user_id: Uuid) -> Result<u64, MailRecordsError> {
        sqlx::query(
            "DELETE FROM mail_deliveries AS delivery USING outbox_messages AS event \
             WHERE event.record_key = $1 \
               AND event.id = delivery.event_id \
               AND event.event_type = delivery.event_type",
        )
        .bind(user_id.to_string())
        .execute(&self.pool)
        .await
        .map(|removed| removed.rows_affected())
        .map_err(|error| {
            tracing::warn!(error = %error, "the mail records of a user could not be removed");
            MailRecordsError
        })
    }
}

#[cfg(test)]
mod tests;
