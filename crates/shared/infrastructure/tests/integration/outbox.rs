//! The outbox against PostgreSQL: the append in a transaction and the leased relay.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use shared_domain::port::messaging::{MessagePublisher, MessagingError, OutgoingRecord};
use shared_domain::port::outbox::{OutboxMessage, OutboxStore as _};
use shared_domain::port::sampling::OutboxBacklogProbe as _;
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::outbox::{OutboxLease, PgOutboxStore, append};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{Notify, Semaphore};

fn message(number: u128) -> OutboxMessage {
    OutboxMessage {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(number)),
        topic: "service.events.v1".to_owned(),
        key: format!("resource-{number}"),
        event_type: "thing.created".to_owned(),
        payload: format!(r#"{{"n":{number}}}"#),
        trace_parent: None,
    }
}

/// Records what it was given and fails on the record whose payload is `fail_on`.
#[derive(Debug, Default)]
struct Recorder {
    records: Mutex<Vec<OutgoingRecord>>,
    fail_on: Option<String>,
    /// The record whose payload this is is refused by the broker for good.
    reject_on: Option<String>,
}

#[async_trait]
impl MessagePublisher for Recorder {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        if self
            .reject_on
            .as_deref()
            .is_some_and(|payload| record.payload == payload.as_bytes())
        {
            return Err(MessagingError::Rejected);
        }
        if self
            .fail_on
            .as_deref()
            .is_some_and(|payload| record.payload == payload.as_bytes())
        {
            return Err(MessagingError::Unavailable);
        }
        self.records.lock().unwrap().push(record);
        Ok(())
    }
}

fn payloads(recorder: &Recorder) -> Vec<String> {
    recorder
        .records
        .lock()
        .unwrap()
        .iter()
        .map(|record| String::from_utf8(record.payload.clone()).unwrap())
        .collect()
}

fn store(pool: &PgPool) -> PgOutboxStore {
    PgOutboxStore::new(pool.clone())
}

/// Holds every publish until the test opens the gate, and tells the test when the first one starts.
#[derive(Debug)]
struct Gate {
    entered: Notify,
    open: Semaphore,
    records: Mutex<Vec<OutgoingRecord>>,
}

impl Gate {
    fn closed() -> Arc<Self> {
        Arc::new(Self {
            entered: Notify::new(),
            open: Semaphore::new(0),
            records: Mutex::new(Vec::new()),
        })
    }

    /// Waits until the first publish starts; one that never does fails the test.
    async fn entered(&self) {
        tokio::time::timeout(Duration::from_secs(20), self.entered.notified())
            .await
            .expect("a row must be published");
    }

    fn open(&self) {
        self.open.add_permits(1_000_000);
    }
}

#[async_trait]
impl MessagePublisher for Gate {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        self.entered.notify_one();
        self.open.acquire().await.unwrap().forget();
        self.records.lock().unwrap().push(record);
        Ok(())
    }
}

/// Publishes after a pause, so that a batch outlasts a short lease.
#[derive(Debug)]
struct Slow(Duration, Recorder);

#[async_trait]
impl MessagePublisher for Slow {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        tokio::time::sleep(self.0).await;
        self.1.publish(record).await
    }
}

async fn begin(pool: &PgPool) -> Transaction<'static, Postgres> {
    pool.begin().await.unwrap()
}

async fn seed(pool: &PgPool, messages: &[OutboxMessage]) {
    let mut work = begin(pool).await;
    append(&mut work, messages).await.unwrap();
    work.commit().await.unwrap();
}

/// Ends the lease of every claimed row, as a clock that ran past it would.
async fn let_every_lease_run_out(pool: &PgPool) {
    sqlx::query(
        "UPDATE outbox_messages SET claimed_until = now() - interval '1 second' \
         WHERE claim_token IS NOT NULL",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn claimed(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM outbox_messages WHERE claim_token IS NOT NULL OR claimed_until IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

fn keyed(number: u128, key: &str) -> OutboxMessage {
    OutboxMessage {
        key: key.to_owned(),
        ..message(number)
    }
}

async fn count(pool: &PgPool, filter: &str) -> i64 {
    let query = match filter {
        "" => "SELECT count(*) FROM outbox_messages",
        "WHERE published_at IS NOT NULL" => {
            "SELECT count(*) FROM outbox_messages WHERE published_at IS NOT NULL"
        }
        _ => "SELECT count(*) FROM outbox_messages WHERE published_at IS NULL",
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn rows_exist_after_the_commit_and_not_after_a_rollback(pool: PgPool) {
    let mut kept = begin(&pool).await;
    append(&mut kept, &[message(1), message(2)]).await.unwrap();
    let mut dropped = begin(&pool).await;
    append(&mut dropped, &[message(3)]).await.unwrap();
    let invisible = count(&pool, "").await;

    kept.commit().await.unwrap();
    dropped.rollback().await.unwrap();

    assert_eq!(invisible, 0);
    assert_eq!(count(&pool, "").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_message_appended_twice_stays_one_row(pool: PgPool) {
    let mut work = begin(&pool).await;

    append(&mut work, &[message(1), message(1)]).await.unwrap();
    work.commit().await.unwrap();

    assert_eq!(count(&pool, "").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_empty_batch_writes_nothing_and_a_batch_keeps_the_rows_that_were_already_there(
    pool: PgPool,
) {
    let mut work = begin(&pool).await;
    append(&mut work, &[]).await.unwrap();
    append(&mut work, &[message(2)]).await.unwrap();

    // The second `2` has another payload and time: a row that was overwritten would show them.
    let duplicate = OutboxMessage {
        payload: r#"{"n":99}"#.to_owned(),
        ..message(2)
    };
    append(&mut work, &[message(3), duplicate, message(1)])
        .await
        .unwrap();
    work.commit().await.unwrap();

    let recorder = Recorder::default();
    store(&pool).relay_batch(10, &recorder).await.unwrap();
    assert_eq!(
        payloads(&recorder),
        [r#"{"n":2}"#, r#"{"n":3}"#, r#"{"n":1}"#]
    );
    assert_eq!(count(&pool, "").await, 3);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_relay_publishes_pending_rows_in_order_with_key_and_headers_and_marks_them(
    pool: PgPool,
) {
    let mut work = begin(&pool).await;
    append(&mut work, &[message(1), message(2), message(3)])
        .await
        .unwrap();
    work.commit().await.unwrap();
    let recorder = Recorder::default();

    let report = store(&pool).relay_batch(2, &recorder).await.unwrap();

    assert_eq!(report.published, 2);
    assert_eq!(report.failure, None);
    assert_eq!(payloads(&recorder), [r#"{"n":1}"#, r#"{"n":2}"#]);
    let first = recorder.records.lock().unwrap()[0].clone();
    assert_eq!(first.topic, "service.events.v1");
    assert_eq!(first.key.as_deref(), Some("resource-1"));
    assert!(
        first
            .headers
            .contains(&("x-event-type".to_owned(), b"thing.created".to_vec()))
    );
    assert_eq!(count(&pool, "WHERE published_at IS NOT NULL").await, 2);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_broker_leaves_the_rest_pending_and_they_publish_after_recovery(pool: PgPool) {
    let mut work = begin(&pool).await;
    append(&mut work, &[message(1), message(2), message(3)])
        .await
        .unwrap();
    work.commit().await.unwrap();
    let down = Recorder {
        fail_on: Some(r#"{"n":2}"#.to_owned()),
        ..Recorder::default()
    };

    let failed = store(&pool).relay_batch(10, &down).await.unwrap();
    let recovered = Recorder::default();
    let after = store(&pool).relay_batch(10, &recovered).await.unwrap();

    assert_eq!(failed.published, 1);
    assert_eq!(failed.failure, Some(MessagingError::Unavailable));
    assert_eq!(after.published, 2);
    assert_eq!(payloads(&recovered), [r#"{"n":2}"#, r#"{"n":3}"#]);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_empty_outbox_publishes_nothing(pool: PgPool) {
    let recorder = Recorder::default();

    let report = store(&pool).relay_batch(10, &recorder).await.unwrap();

    assert_eq!(report.published, 0);
    assert_eq!(payloads(&recorder), Vec::<String>::new());
}

#[sqlx::test(migrations = false)]
async fn a_store_without_the_table_reports_a_store_failure(pool: PgPool) {
    let outcome = store(&pool).relay_batch(1, &Recorder::default()).await;

    assert!(outcome.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_broker_gives_back_the_claim_on_the_rows_it_did_not_reach(pool: PgPool) {
    seed(&pool, &[message(1), message(2), message(3)]).await;
    let down = Recorder {
        fail_on: Some(r#"{"n":2}"#.to_owned()),
        ..Recorder::default()
    };

    let report = store(&pool).relay_batch(10, &down).await.unwrap();

    assert_eq!(report.published, 1);
    assert_eq!(report.unmarked, 0);
    assert_eq!(claimed(&pool).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claimed_row_is_not_taken_by_another_relay_until_its_lease_runs_out(pool: PgPool) {
    seed(&pool, &[message(1), message(2)]).await;
    let stalled = Gate::closed();
    let first = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let second = Recorder::default();

    let during = store(&pool).relay_batch(10, &second).await.unwrap();
    let_every_lease_run_out(&pool).await;
    let after = store(&pool).relay_batch(10, &second).await.unwrap();
    first.abort();

    assert_eq!(during.published, 0);
    assert_eq!(payloads(&second), [r#"{"n":1}"#, r#"{"n":2}"#]);
    assert_eq!(after.published, 2);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relay_that_lost_its_lease_cannot_mark_the_rows_another_relay_claimed(pool: PgPool) {
    seed(&pool, &[message(1), message(2), message(3)]).await;
    let stalled = Gate::closed();
    let slow = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let_every_lease_run_out(&pool).await;
    let takeover = Recorder::default();
    let second = store(&pool).relay_batch(10, &takeover).await.unwrap();

    stalled.open();
    let first = slow.await.unwrap().unwrap();

    assert_eq!(second.published, 3);
    assert_eq!(first.published, 0);
    assert_eq!(first.unmarked, 3);
    assert_eq!(first.failure, None);
    assert_eq!(stalled.records.lock().unwrap().len(), 3);
    assert_eq!(count(&pool, "WHERE published_at IS NOT NULL").await, 3);
    assert_eq!(claimed(&pool).await, 0);
}

/// The condition of the consumers that deduplicate by envelope id (notification-service ADR 0017, at
/// least once, client-side deduplication): a row published again after its lease ran out carries the
/// identical key, envelope id (the stored event id) and bytes. The relay builds the record from the
/// stored row only; it generates no uuid and no timestamp.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_published_again_after_its_lease_ran_out_carries_the_identical_envelope_id_and_bytes(
    pool: PgPool,
) {
    let id = uuid::Uuid::from_u128(7);
    let envelope = format!(
        r#"{{"id":"{id}","type":"thing.created","occurredAt":"2026-12-20T10:00:00Z","data":{{"n":7}}}}"#
    );
    let mut original = message(7);
    original.payload = envelope.clone();
    seed(&pool, &[original]).await;
    let stalled = Gate::closed();
    let first = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let_every_lease_run_out(&pool).await;
    let again = Recorder::default();
    store(&pool).relay_batch(10, &again).await.unwrap();
    stalled.open();
    let lost = first.await.unwrap().unwrap();

    assert_eq!(lost.unmarked, 1);
    let before = stalled.records.lock().unwrap().clone();
    let after = again.records.lock().unwrap().clone();
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_eq!(before, after);
    assert_eq!(before[0].key.as_deref(), Some("resource-7"));
    assert_eq!(before[0].payload, envelope.as_bytes());
    assert!(
        before[0]
            .headers
            .contains(&("x-event-id".to_owned(), id.to_string().into_bytes()))
    );
    let stored: String = sqlx::query_scalar("SELECT payload FROM outbox_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, envelope);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relay_whose_lease_ran_out_but_whose_rows_nobody_took_still_marks_them(pool: PgPool) {
    seed(&pool, &[message(1)]).await;
    let stalled = Gate::closed();
    let slow = {
        let held = store(&pool);
        let gate = Arc::clone(&stalled);
        tokio::spawn(async move { held.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let_every_lease_run_out(&pool).await;
    let expired: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_messages WHERE claimed_until < now() AND published_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    stalled.open();
    let report = slow.await.unwrap().unwrap();

    assert_eq!(expired, 1);
    assert_eq!(report.published, 1);
    assert_eq!(report.unmarked, 0);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_rows_of_one_key_go_out_one_per_batch_in_order_while_other_keys_go_with_them(
    pool: PgPool,
) {
    seed(
        &pool,
        &[
            keyed(1, "a"),
            keyed(2, "a"),
            keyed(3, "b"),
            keyed(4, "a"),
            keyed(5, "b"),
        ],
    )
    .await;
    let recorder = Recorder::default();
    let relay = store(&pool);

    let first = relay.relay_batch(10, &recorder).await.unwrap();
    let second = relay.relay_batch(10, &recorder).await.unwrap();
    let third = relay.relay_batch(10, &recorder).await.unwrap();
    let fourth = relay.relay_batch(10, &recorder).await.unwrap();

    assert_eq!(
        [
            first.published,
            second.published,
            third.published,
            fourth.published
        ],
        [2, 2, 1, 0]
    );
    let order: Vec<String> = payloads(&recorder);
    assert_eq!(
        order,
        [
            r#"{"n":1}"#,
            r#"{"n":3}"#,
            r#"{"n":2}"#,
            r#"{"n":5}"#,
            r#"{"n":4}"#
        ]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_is_not_claimed_while_an_earlier_row_of_its_key_is_claimed_and_unpublished(
    pool: PgPool,
) {
    seed(&pool, &[keyed(1, "a"), keyed(2, "a"), keyed(3, "b")]).await;
    let stalled = Gate::closed();
    let holder = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(1, gate.as_ref()).await })
    };
    stalled.entered().await;
    let other = Recorder::default();

    let while_leased = store(&pool).relay_batch(10, &other).await.unwrap();
    let_every_lease_run_out(&pool).await;
    let after_expiry = store(&pool).relay_batch(10, &other).await.unwrap();
    holder.abort();

    assert_eq!(while_leased.published, 1);
    assert_eq!(payloads(&other)[0], r#"{"n":3}"#);
    assert_eq!(after_expiry.published, 1);
    assert_eq!(payloads(&other)[1], r#"{"n":1}"#);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn concurrent_relays_never_publish_a_row_twice_within_a_lease(pool: PgPool) {
    let messages: Vec<OutboxMessage> = (1..=120).map(message).collect();
    seed(&pool, &messages).await;
    let recorder = Arc::new(Recorder::default());
    let relays: Vec<_> = (0..4)
        .map(|_| {
            let (store, recorder) = (store(&pool), Arc::clone(&recorder));
            tokio::spawn(async move {
                loop {
                    let report = store.relay_batch(7, recorder.as_ref()).await.unwrap();
                    if report.published == 0 {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
            })
        })
        .collect();
    for relay in relays {
        relay.await.unwrap();
    }

    let published = payloads(&recorder);
    let distinct: BTreeSet<&String> = published.iter().collect();
    assert_eq!(published.len(), 120);
    assert_eq!(distinct.len(), 120);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_stops_when_the_lease_left_no_longer_covers_a_publish_and_gives_the_rest_back(
    pool: PgPool,
) {
    seed(&pool, &[message(1), message(2), message(3), message(4)]).await;
    let short = store(&pool).with_lease(OutboxLease {
        duration: Duration::from_secs(3),
        publish_timeout: Duration::from_secs(2),
    });
    // The first publish starts with the lease almost whole (0 s + 2 s < 3 s); after it 1.5 s have
    // passed and 1.5 s + 2 s is more than 3 s, so the batch stops: one second of margin each way.
    let slow = Slow(Duration::from_millis(1500), Recorder::default());

    let report = short.relay_batch(10, &slow).await.unwrap();

    assert_eq!(report.published, 1);
    assert_eq!(report.unmarked, 0);
    assert_eq!(report.failure, None);
    assert_eq!(payloads(&slow.1), [r#"{"n":1}"#]);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 3);
    assert_eq!(claimed(&pool).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_claim_leaves_no_transaction_open_while_the_broker_is_stalled(pool: PgPool) {
    seed(&pool, &[message(1)]).await;
    let stalled = Gate::closed();
    let holder = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;

    let idle_in_transaction: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND state LIKE 'idle in transaction%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // Only the backends of the role that the relay's pool uses: an autovacuum worker, which has no
    // role, holds a horizon of its own while it analyzes the catalogs of a new database.
    let holding_the_horizon: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND pid <> pg_backend_pid() \
         AND usename = current_user \
         AND (backend_xid IS NOT NULL OR backend_xmin IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    stalled.open();
    holder.await.unwrap().unwrap();

    assert_eq!(idle_in_transaction, 0);
    assert_eq!(holding_the_horizon, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_rejected_row_counts_its_attempts_and_blocks_only_its_own_key(pool: PgPool) {
    seed(&pool, &[keyed(1, "a"), keyed(2, "a"), keyed(3, "b")]).await;
    let refusing = Recorder {
        reject_on: Some(r#"{"n":1}"#.to_owned()),
        ..Recorder::default()
    };

    let first = store(&pool).relay_batch(10, &refusing).await.unwrap();
    store(&pool).relay_batch(10, &refusing).await.unwrap();

    assert_eq!(first.rejected, 1);
    assert_eq!(payloads(&refusing), [r#"{"n":3}"#]);
    let attempts: Vec<i32> =
        sqlx::query_scalar("SELECT attempts FROM outbox_messages ORDER BY position")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(attempts, [2, 0, 0]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_oversized_event_is_refused_before_anything_is_written(pool: PgPool) {
    let oversized = OutboxMessage {
        payload: "x".repeat(70_000),
        ..message(2)
    };
    let mut work = begin(&pool).await;

    let outcome = append(&mut work, &[message(1), oversized]).await;
    work.commit().await.unwrap();

    assert!(outcome.is_err());
    assert_eq!(count(&pool, "").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_trace_context_is_stored_and_goes_out_as_a_header(pool: PgPool) {
    let traced = OutboxMessage {
        trace_parent: Some("00-trace".to_owned()),
        ..message(1)
    };
    seed(&pool, &[traced]).await;
    let recorder = Recorder::default();

    store(&pool).relay_batch(1, &recorder).await.unwrap();

    let headers = recorder.records.lock().unwrap()[0].headers.clone();
    assert!(headers.contains(&("traceparent".to_owned(), b"00-trace".to_vec())));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_transaction_of_a_key_waits_for_the_first_one(pool: PgPool) {
    let mut first = begin(&pool).await;
    append(&mut first, &[keyed(1, "a")]).await.unwrap();
    let second = {
        let pool = pool.clone();
        tokio::spawn(async move { seed(&pool, &[keyed(2, "a")]).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let blocked = !second.is_finished();

    first.commit().await.unwrap();
    second.await.unwrap();
    let recorder = Recorder::default();
    store(&pool).relay_batch(10, &recorder).await.unwrap();

    assert!(blocked);
    assert_eq!(payloads(&recorder), [r#"{"n":1}"#]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_backlog_counts_the_unpublished_rows_and_the_age_of_the_oldest(pool: PgPool) {
    let empty = store(&pool).backlog().await.unwrap();
    seed(&pool, &[message(1), message(2)]).await;
    sqlx::query("UPDATE outbox_messages SET created_at = now() - interval '90 seconds'")
        .execute(&pool)
        .await
        .unwrap();

    let waiting = store(&pool).backlog().await.unwrap();

    assert_eq!((empty.pending, empty.oldest_age), (0, Duration::ZERO));
    assert_eq!(waiting.pending, 2);
    assert!(waiting.oldest_age >= Duration::from_secs(90), "{waiting:?}");
}

#[sqlx::test(migrations = false)]
async fn a_backlog_without_the_table_is_unavailable(pool: PgPool) {
    assert!(store(&pool).backlog().await.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn two_appends_of_the_same_keys_in_opposite_order_do_not_deadlock(pool: PgPool) {
    for round in 0..20_u128 {
        let number = |offset: u128| round.wrapping_mul(4).wrapping_add(offset);
        let numbers = (number(1), number(2), number(3), number(4));
        let forward = [keyed(numbers.0, "a"), keyed(numbers.1, "b")];
        let backward = [keyed(numbers.2, "b"), keyed(numbers.3, "a")];
        let appends = async { tokio::join!(seed(&pool, &forward), seed(&pool, &backward)) };
        tokio::time::timeout(Duration::from_secs(10), appends)
            .await
            .expect("neither transaction waits for ever");
    }

    assert_eq!(count(&pool, "").await, 80);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_old_published_rows_are_purged_and_in_bounded_batches(pool: PgPool) {
    seed(
        &pool,
        &[keyed(1, "a"), keyed(2, "b"), keyed(3, "c"), keyed(4, "d")],
    )
    .await;
    sqlx::query(
        "UPDATE outbox_messages SET published_at = now() - CASE record_key \
         WHEN 'c' THEN interval '1 hour' ELSE interval '30 days' END WHERE record_key <> 'd'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let week = Duration::from_hours(7 * 24);

    let first = store(&pool).purge_published(week, 1).await.unwrap();
    let second = store(&pool).purge_published(week, 10).await.unwrap();
    let third = store(&pool).purge_published(week, 10).await.unwrap();

    assert_eq!((first, second, third), (1, 1, 0));
    assert_eq!(count(&pool, "").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_purge_of_published_rows_is_served_by_its_index(pool: PgPool) {
    let mut work = begin(&pool).await;
    sqlx::query("SET LOCAL enable_seqscan = off")
        .execute(&mut *work)
        .await
        .unwrap();
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN SELECT position FROM outbox_messages \
         WHERE published_at < now() ORDER BY published_at LIMIT 10",
    )
    .fetch_all(&mut *work)
    .await
    .unwrap();

    assert!(
        plan.join("\n").contains("outbox_messages_published_idx"),
        "{plan:?}"
    );
}

/// Takes the table away while a row is on its way, so that the relay cannot mark it.
#[derive(Debug)]
struct Saboteur(PgPool);

#[async_trait]
impl MessagePublisher for Saboteur {
    async fn publish(&self, _record: OutgoingRecord) -> Result<(), MessagingError> {
        sqlx::query("ALTER TABLE outbox_messages RENAME TO outbox_taken_away")
            .execute(&self.0)
            .await
            .unwrap();
        Ok(())
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_relay_that_cannot_mark_its_rows_twice_reports_it(pool: PgPool) {
    seed(&pool, &[message(1)]).await;

    let report = store(&pool)
        .relay_batch(10, &Saboteur(pool.clone()))
        .await
        .unwrap();

    assert!(report.settle_failed);
    assert_eq!((report.published, report.unmarked), (0, 0));
}

/// The statistics say that next to nothing waits, as after a quiet time that ended in a burst.
/// The claim must still cost one look up per row, not a scan of the backlog per row.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_claim_stays_fast_when_the_statistics_miss_the_backlog(pool: PgPool) {
    let insert = "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, \
                  published_at) SELECT gen_random_uuid(), 't', 'k' || n, 'e', '{}', \
                  CASE WHEN $1 THEN now() END FROM generate_series(1, $2) AS n";
    sqlx::query("ALTER TABLE outbox_messages SET (autovacuum_enabled = false)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(insert)
        .bind(true)
        .bind(100_000_i32)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("ANALYZE outbox_messages")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(insert)
        .bind(false)
        .bind(200_000_i32)
        .execute(&pool)
        .await
        .unwrap();
    let limited = pool
        .connect_options()
        .as_ref()
        .clone()
        .options([("statement_timeout", "1s")]);
    let impatient = PgOutboxStore::new(PgPool::connect_with(limited).await.unwrap());

    let report = impatient.relay_batch(100, &Recorder::default()).await;

    assert_eq!(report.map(|report| report.published), Ok(100));
}
