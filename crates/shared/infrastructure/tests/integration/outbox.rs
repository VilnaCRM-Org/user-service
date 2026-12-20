use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::messaging::{MessagePublisher, MessagingError, OutgoingRecord};
use shared_domain::port::outbox::{OutboxMessage, OutboxStore as _};
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::persistence::outbox::{PgOutboxStore, append};
use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use test_support::clock::FakeClock;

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
}

#[async_trait]
impl MessagePublisher for Recorder {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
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
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(at(1000)));
    PgOutboxStore::new(pool.clone(), clock)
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
