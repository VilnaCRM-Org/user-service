use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_domain::port::kv::KeyValueError;
use sqlx::PgPool;
use test_support::log::LogRecorder;

use super::{
    LOG_INTERVAL, MAX_CONNECTIONS, PgFallbackStore, RETRY_AFTER, from_millis, hashed, seconds,
    standby_settings,
};
use crate::persistence::{PostgresSettings, pool};

#[test]
fn the_pool_is_small_and_its_timeouts_are_short() {
    let web = PostgresSettings {
        url: "postgres://app:unused@127.0.0.1:1/app".to_owned(),
        max_connections: 8,
        min_connections: 2,
        test_before_acquire: true,
        statement_cache_capacity: 100,
        acquire_timeout: Duration::from_secs(2),
        idle_timeout: pool::DEFAULT_IDLE_TIMEOUT,
        max_lifetime: pool::DEFAULT_MAX_LIFETIME,
        lock_timeout: pool::DEFAULT_LOCK_TIMEOUT,
        idle_in_transaction_timeout: pool::DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT,
        statement_timeout: Duration::from_secs(5),
    };

    let standby = standby_settings(&web);

    assert_eq!(standby.url, web.url);
    assert_eq!(standby.max_connections, MAX_CONNECTIONS);
    assert_eq!(standby.min_connections, 0);
    assert!(standby.lock_timeout < standby.statement_timeout);
    assert!(standby.statement_timeout < standby.acquire_timeout);
    assert!(standby.acquire_timeout < web.acquire_timeout);
}

#[test]
fn a_key_is_kept_as_its_digest() {
    assert_eq!(hashed("signin:email:a@b.co").len(), 32);
    assert_ne!(hashed("a"), hashed("b"));
}

#[test]
fn a_time_before_the_epoch_is_the_epoch() {
    let before: SystemTime = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();

    assert!(seconds(before).abs() < f64::EPSILON);
}

#[test]
fn a_time_that_has_passed_leaves_nothing() {
    assert_eq!(from_millis(-5), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn a_database_that_fails_is_logged_once_in_an_interval() {
    let (recorder, _guard) = LogRecorder::install();
    let pool = PgPool::connect_lazy("postgres://app:unused@127.0.0.1:1/app").unwrap();
    let store = PgFallbackStore::new(pool);
    let fail = || store.answer::<()>(Err(sqlx::Error::PoolTimedOut));

    let answers = [fail(), fail()];
    let within_the_interval = recorder.lines();
    tokio::time::advance(LOG_INTERVAL).await;
    fail().unwrap_err();

    let unavailable = KeyValueError::Unavailable {
        retry_after: RETRY_AFTER,
    };
    assert_eq!(answers, [Err(unavailable), Err(unavailable)]);
    assert_eq!(within_the_interval.len(), 1);
    assert_eq!(within_the_interval[0].level, tracing::Level::ERROR);
    assert_eq!(
        within_the_interval[0].message,
        "the standby of valkey failed"
    );
    assert_eq!(
        within_the_interval[0].field("error"),
        Some("pool timed out while waiting for an open connection")
    );
    assert_eq!(recorder.lines().len(), 2);
}
