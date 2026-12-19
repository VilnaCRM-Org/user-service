//! The events of a social identity change in the outbox table.
//!
//! The event is appended once the link or the unlink is stored, as the PHP service published it
//! after the flush; the relay publishes it to the events topic.

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::outbox;
use sqlx::PgPool;
use user_domain::social::{EventsFailed, SocialEventSink};

/// Appends the events to the outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgSocialEvents {
    pool: PgPool,
}

impl PgSocialEvents {
    /// The sink over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SocialEventSink for PgSocialEvents {
    async fn append(&self, message: OutboxMessage) -> Result<(), EventsFailed> {
        let mut connection = self.pool.acquire().await.map_err(|error| {
            tracing::error!(%error, "the outbox is unavailable");
            EventsFailed
        })?;
        outbox::append(&mut connection, &[message])
            .await
            .map_err(|error| {
                tracing::error!(%error, "the social identity event could not be appended");
                EventsFailed
            })
    }
}
