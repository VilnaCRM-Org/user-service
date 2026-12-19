//! The account notifications in the outbox table.
//!
//! The notification is appended by the subscriber that consumed the event, and the relay publishes
//! it to the `notifications` topic. The envelope id is derived from the event, so a redelivery of
//! the event appends nothing new.

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::outbox;
use sqlx::PgPool;
use user_domain::notification::{NotificationQueue, NotificationQueueError};

/// Appends the notifications to the outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgNotificationQueue {
    pool: PgPool,
}

impl PgNotificationQueue {
    /// The queue over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl NotificationQueue for PgNotificationQueue {
    async fn queue(&self, message: OutboxMessage) -> Result<(), NotificationQueueError> {
        let mut connection = self.pool.acquire().await.map_err(|error| {
            tracing::error!(%error, "the outbox is unavailable");
            NotificationQueueError
        })?;
        outbox::append(&mut connection, &[message])
            .await
            .map_err(|error| {
                tracing::error!(%error, "the account notification could not be appended");
                NotificationQueueError
            })
    }
}

#[cfg(test)]
mod tests;
