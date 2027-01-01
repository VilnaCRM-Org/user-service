//! The outbox table: rows are appended in the transaction of the change that raised them and
//! relayed to the broker in order.
//!
//! The relay works in three steps, and only the first and the last touch the database, each as one
//! short statement:
//!
//! 1. **Claim.** One `UPDATE` takes up to a batch of unpublished rows under a lease: it stamps
//!    `claim_token` (unique to this claim) and `claimed_until` (`now()` plus the lease). The rows
//!    are chosen with `FOR UPDATE SKIP LOCKED`, so concurrent relays take disjoint rows, and a row
//!    whose lease has not run out is skipped.
//! 2. **Publish.** The broker is written to with no transaction and no pooled connection held, so a
//!    broker stall holds no row lock and no `xmin` horizon. Each publish is bounded by the
//!    delivery timeout, which is shorter than the lease; the relay stops a batch when the time
//!    left on its lease no longer covers one more publish.
//! 3. **Mark.** One `UPDATE` sets `published_at` on the rows that were acknowledged and clears the
//!    claim on the rest, but only on rows that still carry this claim's token and expiry. A relay
//!    whose lease ran out and whose rows another relay claimed marks nothing. A statement that
//!    fails is tried once more; if it fails again the rows stay claimed until their lease runs out.
//!
//! **A refused row.** A broker that cannot be reached ends the batch. A broker that refuses one
//! record (`MessagingError::Rejected`) does not: the row is released with `attempts` raised by one
//! and the relay goes on with the rest of the batch. A batch holds one row per key, so the rows
//! after the refused one are of other keys, and the order within a key is kept (the later rows of
//! the refused key stay blocked behind it). The row is tried again on every round and never
//! dropped or parked.
//!
//! **Order.** A row is claimable only when no row with a lower position and the same `record_key`
//! is unpublished, claimed or not, so the rows of a key go out one at a time, in order, however
//! many relays run. A batch therefore holds at most one row of a key.
//!
//! **Delivery** is at least once: a relay that published and lost its lease before it marked leaves
//! the row to be published again, and the consumers deduplicate by event id.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::UuidGenerator as _;
use shared_domain::port::messaging::{
    HEADER_EVENT_ID, HEADER_EVENT_TYPE, MessagePublisher, MessagingError, OutgoingRecord,
};
use shared_domain::port::outbox::{
    OutboxMessage, OutboxStore, OutboxStoreError, RelayReport, ReplayError,
};
use shared_domain::value_object::uuid::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use tokio::time::Instant;

use crate::id::UuidV7Generator;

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

/// Claims a batch under a lease. `position` orders the rows; a row is taken only when it is
/// unpublished, its lease is free or spent, and it is the first unpublished row of its key.
/// `min(position)` keeps that guard one probe of `outbox_messages_unsent_key_idx` per candidate:
/// a `NOT EXISTS` may be planned as an anti-join over the whole backlog. The
/// subquery runs once (`= ANY(ARRAY(..))`, as the reaper does), so `SKIP LOCKED` locks exactly the
/// rows that are updated.
const CLAIM: &str = "\
    UPDATE outbox_messages SET claim_token = $1, claimed_until = now() + make_interval(secs => $2) \
    WHERE position = ANY(ARRAY( \
        SELECT candidate.position FROM outbox_messages AS candidate \
        WHERE candidate.published_at IS NULL \
          AND (candidate.claimed_until IS NULL OR candidate.claimed_until < now()) \
          AND candidate.position = ( \
              SELECT min(earliest.position) FROM outbox_messages AS earliest \
              WHERE earliest.record_key = candidate.record_key \
                AND earliest.published_at IS NULL) \
        ORDER BY candidate.position LIMIT $3 FOR UPDATE SKIP LOCKED)) \
    RETURNING position, id, topic, record_key, event_type, payload, occurred_at, claimed_until";

/// Marks the acknowledged rows published and gives back the claim on the others, but only on the
/// rows that still carry this claim: a relay whose lease ran out and whose rows were claimed again
/// matches none. The claimed positions drive the statement through the primary key; the token and
/// the expiry then guard each row. It answers one row per row it matched, `true` for a row that it
/// marked.
const SETTLE: &str = "\
    UPDATE outbox_messages \
    SET published_at = CASE WHEN position = ANY($3) THEN $1 END, \
        attempts = attempts + CASE WHEN position = ANY($6) THEN 1 ELSE 0 END, \
        claim_token = NULL, claimed_until = NULL \
    WHERE position = ANY($5) AND claim_token = $2 AND claimed_until = $4 \
      AND published_at IS NULL \
    RETURNING published_at IS NOT NULL";

/// The terms of the lease that a relay takes on the rows it claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutboxLease {
    /// How long a claim holds its rows before another relay may take them.
    pub duration: Duration,
    /// The longest one publish may take: the delivery timeout of the producer. It is shorter than
    /// `duration`, and a batch stops once the lease left no longer covers one more publish.
    pub publish_timeout: Duration,
}

impl OutboxLease {
    /// 30 s of lease over a publish bounded by 5 s: the defaults of `OUTBOX_LEASE_MS` and
    /// `KAFKA_DELIVERY_TIMEOUT_MS`.
    pub const DEFAULT: Self = Self {
        duration: Duration::from_secs(30),
        publish_timeout: Duration::from_secs(5),
    };

    /// Whether a publish that starts once `spent` of the lease has passed ends before the lease
    /// does, even when it takes the whole `publish_timeout`.
    fn covers_a_publish(self, spent: Duration) -> bool {
        spent.saturating_add(self.publish_timeout) < self.duration
    }
}

/// The outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgOutboxStore {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    lease: OutboxLease,
}

/// A row of the outbox with its position.
struct Row {
    position: i64,
    message: OutboxMessage,
}

/// The rows that one relay holds under a lease.
struct Claim {
    token: uuid::Uuid,
    until: OffsetDateTime,
    /// When the claim statement was sent, so the lease on the database side ends no earlier than
    /// `sent_at + duration`.
    sent_at: Instant,
    rows: Vec<Row>,
}

/// What became of one row of a claim.
enum Step {
    Published,
    /// The lease left no longer covers one more publish.
    LeaseSpent,
    Failed(MessagingError),
}

/// What publishing a claim did.
struct Published {
    positions: Vec<i64>,
    /// The rows the broker refused.
    rejected: Vec<i64>,
    /// The failure that ended the batch: the broker could not be reached.
    failure: Option<MessagingError>,
}

impl PgOutboxStore {
    /// The store over `pool`; `clock` stamps `published_at`. The lease is the default one.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self {
            pool,
            clock,
            lease: OutboxLease::DEFAULT,
        }
    }

    /// The same store claiming its rows under `lease`.
    #[must_use]
    pub const fn with_lease(mut self, lease: OutboxLease) -> Self {
        self.lease = lease;
        self
    }

    async fn relay(
        &self,
        limit: u32,
        publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, sqlx::Error> {
        let Some(claim) = self.claim(limit).await? else {
            return Ok(RelayReport::IDLE);
        };
        let outcome = self.publish(&claim, publisher).await;
        let (marked, settle_failed) = self.settle_or_report(&claim, &outcome).await;
        Ok(RelayReport {
            published: marked,
            unmarked: if settle_failed {
                0
            } else {
                outcome.positions.len().saturating_sub(marked)
            },
            failure: outcome.failure,
            rejected: outcome.rejected.len(),
            settle_failed,
        })
    }

    /// Marks the rows, twice if the first try fails; a second failure is reported, not raised: the
    /// rows stay claimed until their lease runs out and are published again.
    async fn settle_or_report(&self, claim: &Claim, outcome: &Published) -> (usize, bool) {
        self.settle_twice(claim, outcome)
            .await
            .map_or_else(|error| settle_gave_up(&error), |marked| (marked, false))
    }

    /// Takes up to `limit` rows under a new token, in one statement and so in one short
    /// transaction. The rows come back in order of position; none, when nothing can be claimed.
    async fn claim(&self, limit: u32) -> Result<Option<Claim>, sqlx::Error> {
        let token = UuidV7Generator.generate().as_uuid();
        let sent_at = Instant::now();
        let fetched = sqlx::query(CLAIM)
            .bind(token)
            .bind(self.lease.duration.as_secs_f64())
            .bind(i64::from(limit))
            .fetch_all(&self.pool)
            .await?;
        let Some(first) = fetched.first() else {
            return Ok(None);
        };
        let until = first.try_get("claimed_until")?;
        let mut rows = fetched.iter().map(row_of).collect::<Result<Vec<_>, _>>()?;
        rows.sort_by_key(|row| row.position);
        Ok(Some(Claim {
            token,
            until,
            sent_at,
            rows,
        }))
    }

    /// Publishes the rows in order while the lease covers one more publish. It stops when the
    /// broker cannot be reached; a row that the broker refuses is skipped (released by
    /// [`Self::settle`] with its attempts counted) and the rows of the other keys go on. The rows
    /// it did not reach stay unpublished and are given back by [`Self::settle`].
    async fn publish(&self, claim: &Claim, publisher: &dyn MessagePublisher) -> Published {
        let mut positions = Vec::with_capacity(claim.rows.len());
        let mut rejected = Vec::new();
        let mut failure = None;
        for row in &claim.rows {
            match self.publish_row(claim, row, publisher).await {
                Step::Published => positions.push(row.position),
                Step::LeaseSpent => break,
                Step::Failed(MessagingError::Rejected) => rejected.push(row.position),
                Step::Failed(error @ MessagingError::Unavailable) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        Published {
            positions,
            rejected,
            failure,
        }
    }

    async fn publish_row(
        &self,
        claim: &Claim,
        row: &Row,
        publisher: &dyn MessagePublisher,
    ) -> Step {
        if !self.lease.covers_a_publish(claim.sent_at.elapsed()) {
            log_lease_nearly_spent();
            return Step::LeaseSpent;
        }
        match publisher.publish(record_of(row.message.clone())).await {
            Ok(()) => Step::Published,
            Err(error) => Step::Failed(error),
        }
    }

    /// [`Self::settle`], and once more if it failed.
    async fn settle_twice(&self, claim: &Claim, outcome: &Published) -> Result<usize, sqlx::Error> {
        match self.settle(claim, outcome).await {
            Ok(marked) => Ok(marked),
            Err(_first) => self.settle(claim, outcome).await,
        }
    }

    /// Marks the published rows and gives back the rest of the claim. Returns how many rows
    /// were marked: fewer than `positions` when the lease ran out and another relay took rows.
    async fn settle(&self, claim: &Claim, outcome: &Published) -> Result<usize, sqlx::Error> {
        let published_at = OffsetDateTime::from(self.clock.now());
        let answers: Vec<bool> = sqlx::query_scalar(SETTLE)
            .bind(published_at)
            .bind(claim.token)
            .bind(&outcome.positions)
            .bind(claim.until)
            .bind(
                claim
                    .rows
                    .iter()
                    .map(|row| row.position)
                    .collect::<Vec<_>>(),
            )
            .bind(&outcome.rejected)
            .fetch_all(&self.pool)
            .await?;
        Ok(answers.into_iter().filter(|marked| *marked).count())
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

fn log_lease_nearly_spent() {
    tracing::warn!("the outbox lease is nearly spent; the rest of the batch is given back");
}

/// Logs that the marking failed twice and answers nothing marked, with the failure flagged.
fn settle_gave_up(error: &sqlx::Error) -> (usize, bool) {
    tracing::warn!(error = %error, "the outbox relay could not mark its rows twice");
    (0, true)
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

#[cfg(test)]
mod tests;
