//! The standby of Valkey in PostgreSQL: it answers as Valkey does, also to requests at the same
//! time.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::future::join_all;
use shared_application::rate_limit::InMemoryBuckets;
use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore as _};
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};
use shared_infrastructure::fallback::{PgFallbackStore, StandbyStore as _, standby_settings};
use shared_infrastructure::persistence::{MIGRATOR, connect_lazy};
use sqlx::PgPool;

use crate::in_process::base_config;

const HOUR: Duration = Duration::from_hours(1);

const fn limits(max_attempts: u64) -> FailureLimits {
    FailureLimits {
        window: HOUR,
        max_attempts,
        lock_ttl: HOUR,
    }
}

fn at(seconds: f64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_secs_f64(seconds))
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_statement_and_the_reference_algorithm_agree(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    let memory = InMemoryBuckets::new();
    let spec = BucketSpec {
        max_requests: 3,
        interval: Duration::from_secs(10),
    };
    let times = [
        1_000.0, 1_000.0, 1_000.0, 1_000.0, 1_000.5, 1_003.4, 1_003.4, 1_003.5, 1_010.0, 990.0,
        1_010.0, 1_011.0, 1_020.0, 1_020.0, 1_020.0, 1_020.0, 9_999.0, 9_999.0, 9_999.0, 9_999.0,
        9_999.1,
    ];

    for time in times {
        let expected = memory.consume("bucket", spec, at(time)).await.unwrap();
        let found = store.consume("bucket", spec, at(time)).await.unwrap();
        match (expected, found) {
            (Consumption::Accepted, Consumption::Accepted) => {}
            (
                Consumption::Rejected {
                    retry_after: wanted,
                },
                Consumption::Rejected { retry_after: got },
            ) => assert!(
                wanted.abs_diff(got) <= Duration::from_millis(2),
                "at {time}: {wanted:?} vs {got:?}"
            ),
            (wanted, got) => panic!("at {time}: {wanted:?} vs {got:?}"),
        }
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn requests_at_the_same_time_never_take_more_than_the_bucket_holds(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    let spec = BucketSpec {
        max_requests: 10,
        interval: HOUR,
    };

    let answers = join_all((0..60).map(|_| store.consume("bucket", spec, at(1_000.0)))).await;

    let accepted = answers
        .iter()
        .filter(|answer| matches!(answer, Ok(Consumption::Accepted)))
        .count();
    assert_eq!(accepted, 10);
    assert!(answers.iter().all(Result::is_ok));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn failures_at_the_same_time_lock_exactly_at_the_limit(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    let fail = |times: usize| {
        let store = store.clone();
        async move {
            join_all((0..times).map(|_| store.count_failure("count", "lock", limits(20)))).await
        }
    };

    let below = fail(19).await;
    assert!(below.into_iter().all(|answer| !answer.unwrap()));
    assert_eq!(store.get("lock").await.unwrap(), None);

    let beyond = fail(5).await;
    assert!(beyond.into_iter().all(|answer| answer.unwrap()));
    assert_eq!(store.get("lock").await.unwrap().as_deref(), Some("1"));
    assert_eq!(
        store.get("count").await.unwrap(),
        None,
        "a failure during the lock is not counted for the time after it"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn one_of_the_requests_at_the_same_time_takes_a_state_or_a_marker(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    store.set("state", "flow", HOUR).await.unwrap();

    let taken = join_all((0..20).map(|_| store.get_and_delete("state"))).await;
    let marked = join_all((0..20).map(|_| store.set_if_absent("marker", "1", HOUR))).await;

    assert_eq!(
        taken.into_iter().filter_map(Result::unwrap).count(),
        1,
        "a state is consumed once"
    );
    assert_eq!(
        marked
            .into_iter()
            .filter(|new| *new.as_ref().unwrap())
            .count(),
        1
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn what_has_expired_is_gone_before_the_reaper_deletes_it(pool: PgPool) {
    let store = PgFallbackStore::new(pool.clone());
    store.set("value", "old", HOUR).await.unwrap();
    assert!(store.expires_in("value").await.unwrap().unwrap() <= HOUR);
    assert_eq!(
        store
            .increment_with_window("count", HOUR)
            .await
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        store
            .increment_with_window("count", HOUR)
            .await
            .unwrap()
            .count,
        2
    );
    sqlx::query("UPDATE fallback_entries SET expires_at = now() - INTERVAL '1 millisecond'")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(store.get("value").await.unwrap(), None);
    assert_eq!(store.expires_in("value").await.unwrap(), None);
    assert_eq!(store.get_and_delete("value").await.unwrap(), None);
    assert!(!store.delete("value").await.unwrap());
    assert!(store.set_if_absent("value", "new", HOUR).await.unwrap());
    let window = store.increment_with_window("count", HOUR).await.unwrap();
    assert_eq!(window.count, 1);
    assert!(window.expires_in > Duration::from_mins(30));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_value_is_removed_only_while_it_is_the_one_that_is_meant(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    store.set("lock", "newer", HOUR).await.unwrap();

    assert!(!store.delete_value("lock", "older").await.unwrap());
    assert_eq!(store.get("lock").await.unwrap().as_deref(), Some("newer"));

    assert!(store.delete_value("lock", "newer").await.unwrap());
    assert_eq!(store.get("lock").await.unwrap(), None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removal_counts_what_it_removed(pool: PgPool) {
    let store = PgFallbackStore::new(pool);
    for key in ["a", "b"] {
        store.set(key, "1", HOUR).await.unwrap();
    }
    let keys = ["a", "b", "c"].map(str::to_owned);

    assert_eq!(store.delete_many(&keys).await.unwrap(), 2);
    assert_eq!(store.delete_many(&keys).await.unwrap(), 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn no_key_rests_in_the_clear_and_no_write_waits_for_a_standby_server(pool: PgPool) {
    let store = PgFallbackStore::new(pool.clone());
    store.set("someone@example.com", "1", HOUR).await.unwrap();
    let spec = BucketSpec {
        max_requests: 1,
        interval: HOUR,
    };
    store
        .consume("someone@example.com", spec, at(1.0))
        .await
        .unwrap();

    for table in ["fallback_entries", "fallback_buckets"] {
        let digests: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE key = sha256('someone@example.com')"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(digests, 1, "{table}");
        let unlogged: bool = sqlx::query_scalar(
            "SELECT relpersistence = 'u' FROM pg_class WHERE relname = $1 AND relkind = 'r'",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(unlogged, "{table}");
    }
}

#[tokio::test]
async fn a_database_that_does_not_answer_is_unavailable_within_a_second() {
    let config = base_config("postgres://app:unused@127.0.0.1:1/app");
    let settings = standby_settings(&config.database);
    let store = PgFallbackStore::new(connect_lazy(&settings).unwrap());

    let answer = tokio::time::timeout(Duration::from_secs(3), store.get("key"))
        .await
        .unwrap();

    assert!(matches!(answer, Err(KeyValueError::Unavailable { .. })));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_that_cannot_be_counted_is_unavailable(pool: PgPool) {
    let store = PgFallbackStore::new(pool.clone());
    pool.close().await;

    let answer = store.count_failure("count", "lock", limits(1)).await;

    assert!(matches!(answer, Err(KeyValueError::Unavailable { .. })));
}
