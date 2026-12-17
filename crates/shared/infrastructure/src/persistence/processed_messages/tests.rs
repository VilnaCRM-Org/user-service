use std::time::{Duration, UNIX_EPOCH};

use shared_domain::value_object::uuid::Uuid;
use sqlx::postgres::PgPoolOptions;
use test_support::clock::FakeClock;

use super::*;

const WINDOW: ProcessedWindow = ProcessedWindow {
    lease: Duration::from_mins(5),
    retention: Duration::from_hours(168),
};

fn key() -> MessageKey {
    MessageKey {
        event_id: Uuid::from_uuid(uuid::Uuid::from_u128(7)),
        event_type: "user.registered".to_owned(),
    }
}

/// A log over a pool whose database is not there: every statement fails.
fn unreachable_log() -> PgProcessedMessages {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap();
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_hours(498_514))
            .unwrap(),
    ));
    PgProcessedMessages::new(pool, clock, WINDOW)
}

#[tokio::test]
async fn the_deadlines_are_counted_from_the_clock() {
    let log = unreachable_log();
    let now = log.now();

    assert_eq!(
        PgProcessedMessages::after(now, WINDOW.lease),
        now + time::Duration::minutes(5)
    );
    assert_eq!(
        PgProcessedMessages::after(now, WINDOW.retention),
        now + time::Duration::days(7)
    );
}

#[tokio::test]
async fn a_span_beyond_the_calendar_gives_the_last_instant() {
    let log = unreachable_log();

    let deadline = PgProcessedMessages::after(log.now(), Duration::MAX);

    assert_eq!(deadline.year(), 9999);
}

#[tokio::test]
async fn every_operation_reports_a_failed_database_as_the_store_error() {
    let log = unreachable_log();

    assert_eq!(log.claim(&key()).await, Err(ProcessedStoreError));
    assert_eq!(log.complete(&key()).await, Err(ProcessedStoreError));
    assert_eq!(log.release(&key()).await, Err(ProcessedStoreError));
}
