//! The events of a passkey registration in the outbox table.
//!
//! The event is appended once the credential is stored; the relay publishes it to the events topic.

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::outbox;
use sqlx::PgPool;
use user_domain::passkey::{PasskeyEventSink, PasskeyEventsFailed};

/// Appends the events to the outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasskeyEvents {
    pool: PgPool,
}

impl PgPasskeyEvents {
    /// The sink over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl PasskeyEventSink for PgPasskeyEvents {
    async fn append(&self, message: OutboxMessage) -> Result<(), PasskeyEventsFailed> {
        let mut connection = self.pool.acquire().await.map_err(|error| {
            tracing::error!(%error, "the outbox is unavailable");
            PasskeyEventsFailed
        })?;
        outbox::append(&mut connection, &[message])
            .await
            .map_err(|error| {
                tracing::error!(%error, "the passkey event could not be appended");
                PasskeyEventsFailed
            })
    }
}
