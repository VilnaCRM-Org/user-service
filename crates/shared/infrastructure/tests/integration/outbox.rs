use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::messaging::{MessagePublisher, MessagingError, OutgoingRecord};
use shared_domain::port::outbox::{OutboxMessage, OutboxStore as _};
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::persistence::outbox::{OutboxLease, PgOutboxStore, append};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::log::{LogLine, LogRecorder};
use time::OffsetDateTime;
use tokio::sync::{Notify, Semaphore};

fn at(seconds: u64) -> std::time::SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .and_then(|base| base.checked_add(Duration::from_secs(seconds)))
        .unwrap()
}

fn message(number: u128, seconds: u64) -> OutboxMessage {
    OutboxMessage {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(number)),
        topic: "user.events.v1".to_owned(),
        key: format!("user-{number}"),
        event_type: "user.registered".to_owned(),
        payload: format!(r#"{{"n":{number}}}"#),
        occurred_at: at(seconds),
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
    store_at(pool, 1000)
}

/// A store whose `published_at` is `seconds`, so that a test can tell which relay marked a row.
fn store_at(pool: &PgPool, seconds: u64) -> PgOutboxStore {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(at(seconds)));
    PgOutboxStore::new(pool.clone(), clock)
}

/// The longest a test waits for the relay to start a publish.
const PATIENCE: Duration = Duration::from_secs(10);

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

    /// Waits until a publish has started. A relay that publishes nothing fails the test here and
    /// does not hang it.
    async fn entered(&self) {
        tokio::time::timeout(PATIENCE, self.entered.notified())
            .await
            .expect("the relay starts a publish");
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

/// The lines that the adapter wrote, without those of the database client.
fn adapter_lines(recorder: &LogRecorder) -> Vec<LogLine> {
    recorder
        .lines()
        .into_iter()
        .filter(|line| line.target.starts_with("shared_infrastructure"))
        .collect()
}

async fn seed(pool: &PgPool, messages: &[OutboxMessage]) {
    let mut work = UnitOfWork::begin(pool).await.unwrap();
    append(work.connection(), messages).await.unwrap();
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

async fn published_at(pool: &PgPool) -> Vec<Option<OffsetDateTime>> {
    sqlx::query_scalar("SELECT published_at FROM outbox_messages ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn keyed(number: u128, key: &str) -> OutboxMessage {
    OutboxMessage {
        key: key.to_owned(),
        ..message(number, u64::try_from(number).unwrap())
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
    let mut kept = UnitOfWork::begin(&pool).await.unwrap();
    append(kept.connection(), &[message(1, 0), message(2, 1)])
        .await
        .unwrap();
    let mut dropped = UnitOfWork::begin(&pool).await.unwrap();
    append(dropped.connection(), &[message(3, 2)])
        .await
        .unwrap();
    let invisible = count(&pool, "").await;

    kept.commit().await.unwrap();
    dropped.rollback().await.unwrap();

    assert_eq!(invisible, 0);
    assert_eq!(count(&pool, "").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_message_appended_twice_stays_one_row(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();

    append(work.connection(), &[message(1, 0), message(1, 0)])
        .await
        .unwrap();
    work.commit().await.unwrap();

    assert_eq!(count(&pool, "").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_empty_batch_writes_nothing_and_a_batch_keeps_the_rows_that_were_already_there(
    pool: PgPool,
) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    append(work.connection(), &[]).await.unwrap();
    append(work.connection(), &[message(2, 1)]).await.unwrap();

    // The second `2` has another payload and time: a row that was overwritten would show them.
    let duplicate = OutboxMessage {
        payload: r#"{"n":99}"#.to_owned(),
        ..message(2, 9)
    };
    append(
        work.connection(),
        &[message(3, 2), duplicate, message(1, 0)],
    )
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
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    append(
        work.connection(),
        &[message(1, 0), message(2, 1), message(3, 2)],
    )
    .await
    .unwrap();
    work.commit().await.unwrap();
    let recorder = Recorder::default();

    let report = store(&pool).relay_batch(2, &recorder).await.unwrap();

    assert_eq!(report.published, 2);
    assert_eq!(report.failure, None);
    assert_eq!(payloads(&recorder), [r#"{"n":1}"#, r#"{"n":2}"#]);
    let first = recorder.records.lock().unwrap()[0].clone();
    assert_eq!(first.topic, "user.events.v1");
    assert_eq!(first.key.as_deref(), Some("user-1"));
    assert!(
        first
            .headers
            .contains(&("x-event-type".to_owned(), b"user.registered".to_vec()))
    );
    assert_eq!(count(&pool, "WHERE published_at IS NOT NULL").await, 2);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_broker_leaves_the_rest_pending_and_they_publish_after_recovery(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    append(
        work.connection(),
        &[message(1, 0), message(2, 1), message(3, 2)],
    )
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

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_replay_republishes_the_published_rows_of_the_range_only(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    append(
        work.connection(),
        &[
            message(1, 0),
            message(2, 100),
            message(3, 200),
            message(4, 300),
        ],
    )
    .await
    .unwrap();
    work.commit().await.unwrap();
    let relayed = Recorder::default();
    store(&pool).relay_batch(3, &relayed).await.unwrap();
    let replayed = Recorder::default();

    let count = store(&pool)
        .replay(at(50), at(400), &replayed)
        .await
        .unwrap();

    assert_eq!(count, 2);
    assert_eq!(payloads(&replayed), [r#"{"n":2}"#, r#"{"n":3}"#]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_replay_stops_at_the_first_broker_failure(pool: PgPool) {
    let mut work = UnitOfWork::begin(&pool).await.unwrap();
    append(work.connection(), &[message(1, 0), message(2, 1)])
        .await
        .unwrap();
    work.commit().await.unwrap();
    store(&pool)
        .relay_batch(10, &Recorder::default())
        .await
        .unwrap();
    let down = Recorder {
        fail_on: Some(r#"{"n":1}"#.to_owned()),
        ..Recorder::default()
    };

    let outcome = store(&pool).replay(at(0), at(10), &down).await;

    assert!(outcome.is_err());
}

#[sqlx::test(migrations = false)]
async fn a_store_without_the_table_reports_a_store_failure(pool: PgPool) {
    let outcome = store(&pool).relay_batch(1, &Recorder::default()).await;

    assert!(outcome.is_err());
}

#[sqlx::test(migrations = false)]
async fn a_replay_without_the_table_reports_a_store_failure(pool: PgPool) {
    let outcome = store(&pool)
        .replay(at(0), at(10), &Recorder::default())
        .await;

    assert!(outcome.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_broker_gives_back_the_claim_on_the_rows_it_did_not_reach(pool: PgPool) {
    seed(&pool, &[message(1, 0), message(2, 1), message(3, 2)]).await;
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
    seed(&pool, &[message(1, 0), message(2, 1)]).await;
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
    seed(&pool, &[message(1, 0), message(2, 1), message(3, 2)]).await;
    let stalled = Gate::closed();
    let slow = {
        let (store, gate) = (store_at(&pool, 1000), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let_every_lease_run_out(&pool).await;
    let takeover = Recorder::default();
    let second = store_at(&pool, 2000)
        .relay_batch(10, &takeover)
        .await
        .unwrap();

    stalled.open();
    let first = slow.await.unwrap().unwrap();

    assert_eq!(second.published, 3);
    assert_eq!(first.published, 0);
    assert_eq!(first.unmarked, 3);
    assert_eq!(first.failure, None);
    assert_eq!(stalled.records.lock().unwrap().len(), 3);
    let marked_by_second = Some(OffsetDateTime::from(at(2000)));
    assert_eq!(published_at(&pool).await, vec![marked_by_second; 3]);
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
        r#"{{"id":"{id}","type":"user.registered","occurredAt":"2026-12-20T10:00:00Z","data":{{"n":7}}}}"#
    );
    let mut original = message(7, 0);
    original.payload = envelope.clone();
    seed(&pool, &[original]).await;
    let stalled = Gate::closed();
    let first = {
        let (store, gate) = (store_at(&pool, 1000), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    let_every_lease_run_out(&pool).await;
    let again = Recorder::default();
    store_at(&pool, 2000).relay_batch(10, &again).await.unwrap();
    stalled.open();
    let lost = first.await.unwrap().unwrap();

    assert_eq!(lost.unmarked, 1);
    let before = stalled.records.lock().unwrap().clone();
    let after = again.records.lock().unwrap().clone();
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_eq!(before, after);
    assert_eq!(before[0].key.as_deref(), Some("user-7"));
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
    seed(&pool, &[message(1, 0)]).await;
    let stalled = Gate::closed();
    let slow = {
        // Room for a claim on a loaded machine: a claim that takes longer than the lease less one
        // publish would publish nothing.
        let short = store(&pool).with_lease(OutboxLease {
            duration: Duration::from_secs(3),
            publish_timeout: Duration::from_millis(100),
        });
        let gate = Arc::clone(&stalled);
        tokio::spawn(async move { short.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    tokio::time::sleep(Duration::from_millis(3_100)).await;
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
async fn a_claim_whose_expiry_changed_is_not_marked(pool: PgPool) {
    seed(&pool, &[message(1, 0)]).await;
    let stalled = Gate::closed();
    let slow = {
        let (store, gate) = (store(&pool), Arc::clone(&stalled));
        tokio::spawn(async move { store.relay_batch(10, gate.as_ref()).await })
    };
    stalled.entered().await;
    sqlx::query("UPDATE outbox_messages SET claimed_until = claimed_until + interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();

    stalled.open();
    let report = slow.await.unwrap().unwrap();

    assert_eq!(report.published, 0);
    assert_eq!(report.unmarked, 1);
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 1);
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
    let messages: Vec<OutboxMessage> = (1..=120).map(|number| message(number, 0)).collect();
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
    let (recorder, _guard) = LogRecorder::install();
    seed(
        &pool,
        &[message(1, 0), message(2, 1), message(3, 2), message(4, 3)],
    )
    .await;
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
    let lines = adapter_lines(&recorder);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the outbox lease is nearly spent; the rest of the batch is given back"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_claim_leaves_no_transaction_open_while_the_broker_is_stalled(pool: PgPool) {
    seed(&pool, &[message(1, 0)]).await;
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

const CLAIM_COLUMNS: &str = "SELECT column_name::text, data_type::text, is_nullable::text \
    FROM information_schema.columns \
    WHERE table_schema = current_schema() AND table_name = 'outbox_messages' \
    AND column_name IN ('claim_token', 'claimed_until') ORDER BY column_name";

const UNSENT_KEY_INDEX: &str = "SELECT pg_get_indexdef(index.indexrelid) FROM pg_index AS index \
    JOIN pg_class AS relation ON relation.oid = index.indexrelid \
    WHERE relation.relname = 'outbox_messages_unsent_key_idx' AND index.indisvalid";

#[sqlx::test(migrations = false)]
async fn the_claim_migrations_apply_and_revert_cleanly(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    let columns: Vec<(String, String, String)> = sqlx::query_as(CLAIM_COLUMNS)
        .fetch_all(&pool)
        .await
        .unwrap();
    let index: Vec<String> = sqlx::query_scalar(UNSENT_KEY_INDEX)
        .fetch_all(&pool)
        .await
        .unwrap();

    MIGRATOR.undo(&pool, 20_271_221_000_100).await.unwrap();
    let columns_after_revert: Vec<(String, String, String)> = sqlx::query_as(CLAIM_COLUMNS)
        .fetch_all(&pool)
        .await
        .unwrap();
    let index_after_revert: Vec<String> = sqlx::query_scalar(UNSENT_KEY_INDEX)
        .fetch_all(&pool)
        .await
        .unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    let index_again: Vec<String> = sqlx::query_scalar(UNSENT_KEY_INDEX)
        .fetch_all(&pool)
        .await
        .unwrap();

    assert_eq!(
        columns,
        [
            (
                "claim_token".to_owned(),
                "uuid".to_owned(),
                "YES".to_owned()
            ),
            (
                "claimed_until".to_owned(),
                "timestamp with time zone".to_owned(),
                "YES".to_owned()
            )
        ]
    );
    assert_eq!(index.len(), 1);
    assert!(index[0].contains("(record_key, \"position\")"));
    assert!(index[0].contains("WHERE (published_at IS NULL)"));
    assert_eq!(columns_after_revert, Vec::<(String, String, String)>::new());
    assert_eq!(index_after_revert, Vec::<String>::new());
    assert_eq!(index_again, index);
}

async fn attempts(pool: &PgPool, number: u128) -> i32 {
    sqlx::query_scalar("SELECT attempts FROM outbox_messages WHERE id = $1")
        .bind(uuid::Uuid::from_u128(number))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_the_broker_refuses_for_good_does_not_block_the_other_keys(pool: PgPool) {
    seed(
        &pool,
        &[keyed(1, "a"), keyed(2, "b"), keyed(3, "c"), keyed(4, "a")],
    )
    .await;
    let broker = Recorder {
        reject_on: Some(r#"{"n":1}"#.to_owned()),
        ..Recorder::default()
    };

    let first = store(&pool).relay_batch(10, &broker).await.unwrap();
    let second = store(&pool).relay_batch(10, &broker).await.unwrap();

    assert_eq!(
        (first.published, first.rejected, first.failure),
        (2, 1, None)
    );
    assert_eq!(
        (second.published, second.rejected, second.failure),
        (0, 1, None)
    );
    assert_eq!(payloads(&broker), [r#"{"n":2}"#, r#"{"n":3}"#]);
    assert_eq!(attempts(&pool, 1).await, 2);
    assert_eq!(attempts(&pool, 2).await, 0);
    // The later row of the refused key waits behind it, in order, and nothing stays claimed.
    assert_eq!(count(&pool, "WHERE published_at IS NULL").await, 2);
    assert_eq!(claimed(&pool).await, 0);
}

/// Closes the pool of the store once it has published, so that the marking fails.
#[derive(Debug)]
struct ClosesThePool(PgPool);

#[async_trait]
impl MessagePublisher for ClosesThePool {
    async fn publish(&self, _record: OutgoingRecord) -> Result<(), MessagingError> {
        self.0.close().await;
        Ok(())
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_marking_that_fails_twice_is_reported_and_the_rows_wait_for_their_lease(pool: PgPool) {
    let (recorder, _guard) = LogRecorder::install();
    seed(&pool, &[message(1, 0)]).await;

    let report = store(&pool)
        .relay_batch(10, &ClosesThePool(pool.clone()))
        .await
        .unwrap();

    assert!(report.settle_failed);
    assert_eq!((report.published, report.unmarked), (0, 0));
    let lines = adapter_lines(&recorder);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the outbox relay could not mark its rows twice"
    );
    assert_eq!(
        lines[0].field("error"),
        Some("attempted to acquire a connection on a closed pool")
    );
}

#[sqlx::test(migrations = false)]
async fn the_attempts_column_starts_at_zero_and_goes_with_its_migration(pool: PgPool) {
    MIGRATOR.run(&pool).await.unwrap();
    seed(&pool, &[message(1, 0)]).await;
    let initial = attempts(&pool, 1).await;

    MIGRATOR.undo(&pool, 20_271_221_010_300).await.unwrap();
    let columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = 'outbox_messages' \
         AND column_name = 'attempts'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(initial, 0);
    assert_eq!(columns, 0);
}
