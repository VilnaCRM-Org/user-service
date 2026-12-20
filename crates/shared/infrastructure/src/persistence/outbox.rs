//! The outbox table: rows are appended in the transaction of the change that raised them and
//! relayed to the broker in order.
//!
//! The relay locks its batch with `FOR UPDATE` and no `SKIP LOCKED`: a second relay waits for the
//! first, then sees the rows published and moves on, so the order of the rows of a key is never
//! broken. The locks live in one transaction, which a pooler in transaction mode keeps on one
//! server connection.

use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::messaging::{
    HEADER_EVENT_ID, HEADER_EVENT_TYPE, MessagePublisher, OutgoingRecord,
};
use shared_domain::port::outbox::{
    OutboxMessage, OutboxStore, OutboxStoreError, RelayReport, ReplayError,
};
use shared_domain::value_object::uuid::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;

use super::unit_of_work::UnitOfWork;

/// How many published rows a replay reads at a time.
const REPLAY_PAGE: i64 = 500;

/// Appends `messages` to the outbox on the connection of a unit of work.
///
/// The rows exist when the unit of work commits and not at all when it rolls back. A message that
/// is already there (same `(id, event_type)`) is left as it is.
///
/// # Errors
///
/// The error of the database.
pub async fn append(
    connection: &mut PgConnection,
    messages: &[OutboxMessage],
) -> Result<(), sqlx::Error> {
    if messages.is_empty() {
        return Ok(());
    }
    // One statement for the whole batch: the rows are read from the arrays in the order of the
    // slice, so the positions (which the relay publishes in) follow the order of the events.
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         SELECT id, topic, record_key, event_type, payload, occurred_at \
         FROM unnest($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[], $6::timestamptz[]) \
         WITH ORDINALITY AS batch(id, topic, record_key, event_type, payload, occurred_at, ordinal) \
         ORDER BY ordinal ON CONFLICT (id, event_type) DO NOTHING",
    )
    .bind(
        messages
            .iter()
            .map(|message| message.id.as_uuid())
            .collect::<Vec<_>>(),
    )
    .bind(messages.iter().map(|message| &message.topic).collect::<Vec<_>>())
    .bind(messages.iter().map(|message| &message.key).collect::<Vec<_>>())
    .bind(
        messages
            .iter()
            .map(|message| &message.event_type)
            .collect::<Vec<_>>(),
    )
    .bind(messages.iter().map(|message| &message.payload).collect::<Vec<_>>())
    .bind(
        messages
            .iter()
            .map(|message| OffsetDateTime::from(message.occurred_at))
            .collect::<Vec<_>>(),
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// The outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgOutboxStore {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

/// A row of the outbox with its position.
struct Row {
    position: i64,
    message: OutboxMessage,
}

impl PgOutboxStore {
    /// The store over `pool`; `clock` stamps `published_at`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    async fn relay(
        &self,
        limit: u32,
        publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let fetched = sqlx::query(
            "SELECT position, id, topic, record_key, event_type, payload, occurred_at \
             FROM outbox_messages WHERE published_at IS NULL \
             ORDER BY position LIMIT $1 FOR UPDATE",
        )
        .bind(i64::from(limit))
        .fetch_all(work.connection())
        .await?;
        let rows = fetched.iter().map(row_of).collect::<Result<Vec<_>, _>>()?;
        let mut done = Vec::with_capacity(rows.len());
        let mut failure = None;
        for row in rows {
            match publisher.publish(record_of(row.message)).await {
                Ok(()) => done.push(row.position),
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        let published_at = OffsetDateTime::from(self.clock.now());
        sqlx::query("UPDATE outbox_messages SET published_at = $1 WHERE position = ANY($2)")
            .bind(published_at)
            .bind(&done)
            .execute(work.connection())
            .await?;
        work.commit().await?;
        Ok(RelayReport {
            published: done.len(),
            failure,
        })
    }

    async fn replay_range(
        &self,
        from: SystemTime,
        to: SystemTime,
        publisher: &dyn MessagePublisher,
    ) -> Result<u64, ReplayError> {
        let (from, to) = (OffsetDateTime::from(from), OffsetDateTime::from(to));
        let mut after = 0_i64;
        let mut count = 0_u64;
        loop {
            let page = self
                .page(from, to, after)
                .await
                .map_err(|error| store_failed(&error))?;
            let Some(last) = page.last().map(|row| row.position) else {
                return Ok(count);
            };
            for row in page {
                publisher.publish(record_of(row.message)).await?;
                count = count.saturating_add(1);
            }
            after = last;
        }
    }

    async fn page(
        &self,
        from: OffsetDateTime,
        to: OffsetDateTime,
        after: i64,
    ) -> Result<Vec<Row>, sqlx::Error> {
        sqlx::query(
            "SELECT position, id, topic, record_key, event_type, payload, occurred_at \
             FROM outbox_messages WHERE published_at IS NOT NULL \
             AND occurred_at >= $1 AND occurred_at <= $2 AND position > $3 \
             ORDER BY position LIMIT $4",
        )
        .bind(from)
        .bind(to)
        .bind(after)
        .bind(REPLAY_PAGE)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(row_of)
        .collect()
    }
}

fn row_of(row: &PgRow) -> Result<Row, sqlx::Error> {
    let occurred_at: OffsetDateTime = row.try_get("occurred_at")?;
    Ok(Row {
        position: row.try_get("position")?,
        message: OutboxMessage {
            id: Uuid::from_uuid(row.try_get("id")?),
            topic: row.try_get("topic")?,
            key: row.try_get("record_key")?,
            event_type: row.try_get("event_type")?,
            payload: row.try_get("payload")?,
            occurred_at: SystemTime::from(occurred_at),
        },
    })
}

fn record_of(message: OutboxMessage) -> OutgoingRecord {
    OutgoingRecord {
        topic: message.topic,
        key: Some(message.key),
        payload: message.payload.into_bytes(),
        headers: vec![
            (
                HEADER_EVENT_ID.to_owned(),
                message.id.to_string().into_bytes(),
            ),
            (
                HEADER_EVENT_TYPE.to_owned(),
                message.event_type.into_bytes(),
            ),
        ],
    }
}

fn store_failed(error: &sqlx::Error) -> OutboxStoreError {
    tracing::warn!(error = %error, "the outbox could not be read or written");
    OutboxStoreError
}

#[async_trait]
impl OutboxStore for PgOutboxStore {
    async fn relay_batch(
        &self,
        limit: u32,
        publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, OutboxStoreError> {
        self.relay(limit, publisher)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn replay(
        &self,
        from: SystemTime,
        to: SystemTime,
        publisher: &dyn MessagePublisher,
    ) -> Result<u64, ReplayError> {
        self.replay_range(from, to, publisher).await
    }
}
