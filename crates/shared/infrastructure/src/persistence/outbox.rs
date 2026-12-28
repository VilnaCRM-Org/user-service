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
//!    claim on the rest, but only on rows that still carry this claim's token. A relay whose lease
//!    ran out and whose rows another relay claimed marks nothing. A statement that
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
//! **Append order.** `append` takes a transaction-scoped advisory lock per key, in ascending key
//! order, before it inserts, so two transactions that write events of one aggregate commit in the
//! order of their positions and the relay never sees a later row while an earlier one is still
//! uncommitted. A transaction that also holds row locks can still be chosen as a deadlock victim
//! (`40P01`) and has to be retried as a whole.
//!
//! **Delivery** is at least once: a relay that published and lost its lease before it marked leaves
//! the row to be published again, and the consumers deduplicate by event id.

use std::time::Duration;

use async_trait::async_trait;
use shared_domain::UuidGenerator as _;
use shared_domain::port::messaging::{MessagePublisher, MessagingError, RecordTooLarge};
use shared_domain::port::outbox::{OutboxMessage, OutboxStore, OutboxStoreError, RelayReport};
use shared_domain::port::sampling::{BacklogUnavailable, OutboxBacklog, OutboxBacklogProbe};
use shared_domain::value_object::uuid::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use tokio::time::Instant;

use crate::id::UuidV7Generator;

/// Why nothing was appended. The caller's transaction must be rolled back.
#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    /// An event is larger than the consumers read, so it could never be published.
    #[error(transparent)]
    TooLarge(#[from] RecordTooLarge),
    /// The database failed.
    #[error("the outbox rows could not be written")]
    Database(#[from] sqlx::Error),
}

/// One advisory lock per key, taken in ascending order, held until the transaction ends.
const LOCK_KEYS: &str = "\
    SELECT pg_advisory_xact_lock(hashtextextended(key, 0)) \
    FROM (SELECT DISTINCT key FROM unnest($1::text[]) AS keys(key) ORDER BY key) AS ordered";

/// One statement for the whole batch: the rows are read from the arrays in the order of the
/// slice, so the positions (which the relay publishes in) follow the order of the events.
const INSERT: &str = "\
    INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, trace_parent) \
    SELECT id, topic, record_key, event_type, payload, trace_parent \
    FROM unnest($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[]) \
    WITH ORDINALITY AS batch(id, topic, record_key, event_type, payload, trace_parent, ordinal) \
    ORDER BY ordinal ON CONFLICT (id, event_type) DO NOTHING";

/// Appends `messages` to the outbox on the connection of a transaction.
///
/// The rows exist when the transaction commits and not at all when it rolls back. A message that
/// is already there (same `(id, event_type)`) is left as it is. Every message is checked against
/// the size limit before anything is written.
///
/// # Errors
///
/// [`AppendError`] when an event is too large or the database fails.
pub async fn append(
    connection: &mut PgConnection,
    messages: &[OutboxMessage],
) -> Result<(), AppendError> {
    if messages.is_empty() {
        return Ok(());
    }
    for message in messages {
        message.check_size()?;
    }
    sqlx::query(LOCK_KEYS)
        .bind(column(messages, |message| message.key.clone()))
        .execute(&mut *connection)
        .await?;
    sqlx::query(INSERT)
        .bind(column(messages, |message| message.id.as_uuid()))
        .bind(column(messages, |message| message.topic.clone()))
        .bind(column(messages, |message| message.key.clone()))
        .bind(column(messages, |message| message.event_type.clone()))
        .bind(column(messages, |message| message.payload.clone()))
        .bind(column(messages, |message| message.trace_parent.clone()))
        .execute(connection)
        .await?;
    Ok(())
}

fn column<T>(messages: &[OutboxMessage], value: impl Fn(&OutboxMessage) -> T) -> Vec<T> {
    messages.iter().map(value).collect()
}

/// Claims a batch under a lease. `position` orders the rows; a row is taken only when it is
/// unpublished, its lease is free or spent, and it is the earliest unpublished row of its key. A
/// `min` per row, unlike `NOT EXISTS`, cannot be planned as a join over the whole backlog. The
/// claim reads the pending rows in order until it has its batch, so its time still grows with a
/// backlog of one key ahead of the others, whatever the statistics say (see
/// `docs/operations.md`). The subquery runs once (`= ANY(ARRAY(..))`, as the reaper does), so `SKIP LOCKED` locks exactly the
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
    RETURNING position, id, topic, record_key, event_type, payload, trace_parent";

/// Marks the acknowledged rows published and gives back the claim on the others, but only on the
/// rows that still carry this claim: a relay whose lease ran out and whose rows were claimed again
/// matches none. The claimed positions drive the statement through the primary key; the token then
/// guards each row. It answers one row per row it matched, `true` for a row that it marked.
const SETTLE: &str = "\
    UPDATE outbox_messages \
    SET published_at = CASE WHEN position = ANY($2) THEN now() END, \
        attempts = attempts + CASE WHEN position = ANY($4) THEN 1 ELSE 0 END, \
        claim_token = NULL, claimed_until = NULL \
    WHERE position = ANY($3) AND claim_token = $1 AND published_at IS NULL \
    RETURNING published_at IS NOT NULL";

/// What waits, and for how long the oldest has.
const BACKLOG: &str = "\
    SELECT count(*), COALESCE(EXTRACT(EPOCH FROM now() - min(created_at)), 0)::float8 \
    FROM outbox_messages WHERE published_at IS NULL";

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

    /// Whether a publish that starts `elapsed` into the lease ends before it, however long it takes.
    fn covers(self, elapsed: Duration) -> bool {
        elapsed.saturating_add(self.publish_timeout) < self.duration
    }
}

/// The outbox over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgOutboxStore {
    pool: PgPool,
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
    /// The store over `pool` with the default lease.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self {
            pool,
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
        if fetched.is_empty() {
            return Ok(None);
        }
        let mut rows = fetched.iter().map(row_of).collect::<Result<Vec<_>, _>>()?;
        rows.sort_by_key(|row| row.position);
        Ok(Some(Claim {
            token,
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
                Step::Failed(
                    error @ (MessagingError::Unavailable | MessagingError::Unreadable),
                ) => {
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
        if !self.lease_covers_a_publish(claim) {
            log_lease_nearly_spent();
            return Step::LeaseSpent;
        }
        match publisher.publish(row.message.clone().into_record()).await {
            Ok(()) => Step::Published,
            Err(error) => Step::Failed(error),
        }
    }

    /// Whether a publish that takes the longest it may still ends before the lease does.
    fn lease_covers_a_publish(&self, claim: &Claim) -> bool {
        self.lease.covers(claim.sent_at.elapsed())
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
        let claimed: Vec<i64> = claim.rows.iter().map(|row| row.position).collect();
        let answers: Vec<bool> = sqlx::query_scalar(SETTLE)
            .bind(claim.token)
            .bind(&outcome.positions)
            .bind(claimed)
            .bind(&outcome.rejected)
            .fetch_all(&self.pool)
            .await?;
        Ok(answers.into_iter().filter(|marked| *marked).count())
    }

    async fn oldest(&self) -> Result<OutboxBacklog, sqlx::Error> {
        let (pending, age): (i64, f64) = sqlx::query_as(BACKLOG).fetch_one(&self.pool).await?;
        Ok(OutboxBacklog {
            pending: u64::try_from(pending).unwrap_or_default(),
            oldest_age: Duration::try_from_secs_f64(age).unwrap_or_default(),
        })
    }

    /// Deletes at most `limit` rows that were published longer than `retention` ago and returns
    /// their number. The partial index on `published_at` serves the search.
    ///
    /// # Errors
    ///
    /// The error of the database.
    pub async fn purge_published(
        &self,
        retention: Duration,
        limit: u32,
    ) -> Result<u64, sqlx::Error> {
        let done = sqlx::query(PURGE_PUBLISHED)
            .bind(retention.as_secs_f64())
            .bind(i64::from(limit))
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }
}

fn row_of(row: &PgRow) -> Result<Row, sqlx::Error> {
    Ok(Row {
        position: row.try_get("position")?,
        message: OutboxMessage {
            id: Uuid::from_uuid(row.try_get("id")?),
            topic: row.try_get("topic")?,
            key: row.try_get("record_key")?,
            event_type: row.try_get("event_type")?,
            payload: row.try_get("payload")?,
            trace_parent: row.try_get("trace_parent")?,
        },
    })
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
}

/// The oldest published rows first; two relays do not wait for each other.
const PURGE_PUBLISHED: &str = "\
    DELETE FROM outbox_messages WHERE position = ANY(ARRAY( \
        SELECT position FROM outbox_messages \
        WHERE published_at < now() - make_interval(secs => $1) \
        ORDER BY published_at LIMIT $2 FOR UPDATE SKIP LOCKED))";

#[async_trait]
impl OutboxBacklogProbe for PgOutboxStore {
    async fn backlog(&self) -> Result<OutboxBacklog, BacklogUnavailable> {
        self.oldest().await.map_err(|error| {
            tracing::warn!(error = %error, "the outbox backlog could not be read");
            BacklogUnavailable
        })
    }
}

#[cfg(test)]
mod tests;
