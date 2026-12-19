use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueStore as _;
use test_support::clock::FakeClock;
use test_support::kv::{FakeKeyValueStore, RETRY_AFTER};
use user_domain::lockout::{LockoutPolicy, LockoutStore as _};

use super::{KeyValueLockoutStore, attempts_key, lock_key};

const EMAIL: &str = "lockout@test.com";

struct Fixture {
    clock: Arc<FakeClock>,
    kv: Arc<FakeKeyValueStore>,
    store: KeyValueLockoutStore,
}

fn fixture() -> Fixture {
    let clock = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000))
            .unwrap(),
    ));
    let shared: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    let kv = Arc::new(FakeKeyValueStore::new(shared));
    let store = KeyValueLockoutStore::new(
        Arc::<FakeKeyValueStore>::clone(&kv),
        LockoutPolicy::default(),
    );
    Fixture { clock, kv, store }
}

async fn fail(store: &KeyValueLockoutStore, times: u32) -> bool {
    let mut locked = false;
    for _attempt in 0..times {
        locked = store.record_failure(EMAIL).await.unwrap();
    }
    locked
}

#[test]
fn the_keys_hold_the_sha256_of_the_address() {
    assert_eq!(
        attempts_key("a"),
        "signin_lockout_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
    assert_eq!(
        lock_key("a"),
        "signin_lock_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
}

#[test]
fn the_store_reports_its_policy() {
    assert_eq!(fixture().store.policy(), LockoutPolicy::default());
}

#[test]
fn the_store_reports_the_policy_it_was_given_not_the_default() {
    let policy = LockoutPolicy {
        max_attempts: 3,
        attempt_window: Duration::from_secs(7),
        lock_duration: Duration::from_secs(11),
    };
    assert_ne!(policy, LockoutPolicy::default());
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = KeyValueLockoutStore::new(Arc::new(FakeKeyValueStore::new(clock)), policy);

    assert_eq!(store.policy(), policy);
}

#[tokio::test]
async fn nineteen_failures_do_not_lock() {
    let fixture = fixture();
    assert!(!fail(&fixture.store, 19).await);
    assert!(!fixture.store.is_locked(EMAIL).await.unwrap());
}

#[tokio::test]
async fn the_twentieth_failure_locks_once_and_restarts_the_count() {
    let fixture = fixture();
    assert!(fail(&fixture.store, 20).await);
    assert!(fixture.store.is_locked(EMAIL).await.unwrap());
    assert_eq!(fixture.kv.get(&attempts_key(EMAIL)).await.unwrap(), None);
    assert_eq!(
        fixture.kv.get(&lock_key(EMAIL)).await.unwrap().as_deref(),
        Some("1")
    );
}

#[tokio::test]
async fn failures_during_a_lock_are_not_counted_and_do_not_extend_it() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    fixture.clock.advance(Duration::from_mins(10));
    assert!(fixture.store.record_failure(EMAIL).await.unwrap());
    assert_eq!(fixture.kv.get(&attempts_key(EMAIL)).await.unwrap(), None);
    fixture.clock.advance(Duration::from_mins(5));
    assert!(!fixture.store.is_locked(EMAIL).await.unwrap());
}

#[tokio::test]
async fn the_lock_stands_for_fifteen_minutes() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    fixture.clock.advance(Duration::from_mins(14));
    assert!(fixture.store.is_locked(EMAIL).await.unwrap());
    fixture.clock.advance(Duration::from_mins(1));
    assert!(!fixture.store.is_locked(EMAIL).await.unwrap());
}

#[tokio::test]
async fn failures_inside_the_window_add_up() {
    let fixture = fixture();
    fail(&fixture.store, 19).await;
    fixture.clock.advance(Duration::from_mins(59));
    assert!(fixture.store.record_failure(EMAIL).await.unwrap());
}

#[tokio::test]
async fn the_count_restarts_after_the_window() {
    let fixture = fixture();
    fail(&fixture.store, 19).await;
    fixture.clock.advance(Duration::from_mins(61));
    assert!(!fixture.store.record_failure(EMAIL).await.unwrap());
}

#[tokio::test]
async fn a_success_clears_the_count_and_the_lock() {
    let fixture = fixture();
    fail(&fixture.store, 15).await;
    fixture.store.clear(EMAIL).await.unwrap();
    assert!(!fail(&fixture.store, 10).await);

    fail(&fixture.store, 10).await;
    assert!(fixture.store.is_locked(EMAIL).await.unwrap());
    fixture.store.clear(EMAIL).await.unwrap();
    assert!(!fixture.store.is_locked(EMAIL).await.unwrap());
}

#[tokio::test]
async fn an_account_is_locked_on_its_own() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    assert!(!fixture.store.is_locked("other@test.com").await.unwrap());
}

#[tokio::test]
async fn an_unavailable_store_refuses_every_operation_with_the_retry_hint() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = KeyValueLockoutStore::new(
        Arc::new(FakeKeyValueStore::failing(clock)),
        LockoutPolicy::default(),
    );
    assert_eq!(
        store.is_locked(EMAIL).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store.record_failure(EMAIL).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store.clear(EMAIL).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
}
