use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore, Window};

use super::{FakeKeyValueStore, RETRY_AFTER};
use crate::block_on;
use crate::clock::FakeClock;

const MINUTE: Duration = Duration::from_secs(60);
const UNAVAILABLE: KeyValueError = KeyValueError::Unavailable {
    retry_after: RETRY_AFTER,
};

fn store() -> (Arc<FakeClock>, FakeKeyValueStore) {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock));
    (clock, store)
}

#[test]
fn a_value_is_read_back_until_its_ttl_passes() {
    let (clock, store) = store();
    store.set_now("key", "{\"a\":1}", MINUTE).unwrap();

    assert_eq!(store.get_now("key").unwrap(), Some("{\"a\":1}".to_owned()));
    clock.advance(Duration::from_secs(59));
    assert_eq!(store.get_now("key").unwrap(), Some("{\"a\":1}".to_owned()));
    clock.advance(Duration::from_secs(1));
    assert_eq!(store.get_now("key").unwrap(), None);
}

#[test]
fn set_replaces_the_value_and_restarts_the_ttl() {
    let (clock, store) = store();
    store.set_now("key", "1", MINUTE).unwrap();
    clock.advance_minutes(1);
    store.set_now("key", "2", MINUTE).unwrap();
    clock.advance(Duration::from_secs(30));

    assert_eq!(store.get_now("key").unwrap(), Some("2".to_owned()));
}

#[test]
fn the_counter_counts_inside_a_window_and_starts_over_after_it() {
    let (clock, store) = store();

    assert_eq!(
        store
            .increment_with_window_now("hits", MINUTE)
            .unwrap()
            .count,
        1
    );
    clock.advance(Duration::from_secs(40));
    assert_eq!(
        store
            .increment_with_window_now("hits", MINUTE)
            .unwrap()
            .count,
        2
    );
    clock.advance(Duration::from_secs(40));
    assert_eq!(
        store
            .increment_with_window_now("hits", MINUTE)
            .unwrap()
            .count,
        1
    );
}

#[test]
fn the_counter_continues_a_non_numeric_value_from_zero() {
    let (_clock, store) = store();
    store.set_now("hits", "text", MINUTE).unwrap();

    assert_eq!(
        store
            .increment_with_window_now("hits", MINUTE)
            .unwrap()
            .count,
        1
    );
}

#[test]
fn set_if_absent_stores_once() {
    let (clock, store) = store();

    assert!(store.set_if_absent_now("lock", "a", MINUTE).unwrap());
    assert!(!store.set_if_absent_now("lock", "b", MINUTE).unwrap());
    assert_eq!(store.get_now("lock").unwrap(), Some("a".to_owned()));
    clock.advance_minutes(1);
    assert!(store.set_if_absent_now("lock", "c", MINUTE).unwrap());
}

#[test]
fn get_and_delete_takes_the_value_once() {
    let (_clock, store) = store();
    store.set_now("once", "true", MINUTE).unwrap();

    assert_eq!(
        store.get_and_delete_now("once").unwrap(),
        Some("true".to_owned())
    );
    assert_eq!(store.get_and_delete_now("once").unwrap(), None);
}

#[test]
fn delete_tells_whether_a_value_was_there() {
    let (_clock, store) = store();
    store.set_now("key", "1", MINUTE).unwrap();

    assert!(store.delete_now("key").unwrap());
    assert!(!store.delete_now("key").unwrap());
}

#[test]
fn a_ttl_past_the_end_of_time_still_stores() {
    let (_clock, store) = store();

    store
        .set_now("key", "1", Duration::from_secs(u64::MAX))
        .unwrap();

    assert_eq!(store.get_now("key").unwrap(), Some("1".to_owned()));
}

#[test]
fn a_failing_store_answers_unavailable_to_every_operation() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = FakeKeyValueStore::failing(clock);

    assert_eq!(store.get_now("key"), Err(UNAVAILABLE));
    assert_eq!(store.set_now("key", "1", MINUTE), Err(UNAVAILABLE));
    assert_eq!(
        store.set_if_absent_now("key", "1", MINUTE),
        Err(UNAVAILABLE)
    );
    assert_eq!(
        store.increment_with_window_now("key", MINUTE),
        Err(UNAVAILABLE)
    );
    assert_eq!(store.get_and_delete_now("key"), Err(UNAVAILABLE));
    assert_eq!(store.delete_now("key"), Err(UNAVAILABLE));
    assert_eq!(
        store.count_failure_now("count", "lock", LIMITS),
        Err(UNAVAILABLE)
    );
}

#[test]
fn a_poisoned_store_still_works() {
    let (_clock, store) = store();
    let store = Arc::new(store);
    let poisoner = Arc::clone(&store);
    let joined = std::thread::spawn(move || {
        let _guard = poisoner.entries.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(joined.is_err());

    store.set_now("key", "1", MINUTE).unwrap();

    assert_eq!(store.get_now("key").unwrap(), Some("1".to_owned()));
}

#[test]
fn the_counter_reports_the_time_the_window_has_left() {
    let (clock, store) = store();

    store.increment_with_window_now("hits", MINUTE).unwrap();
    clock.advance(Duration::from_secs(20));
    let window = store.increment_with_window_now("hits", MINUTE).unwrap();

    assert_eq!(
        window,
        Window {
            count: 2,
            expires_in: Duration::from_secs(40)
        }
    );
}

#[test]
fn the_port_answers_like_the_inherent_operations() {
    let (_clock, store) = store();
    let store: &dyn KeyValueStore = &store;

    block_on(async {
        assert_eq!(
            store
                .increment_with_window("hits", MINUTE)
                .await
                .unwrap()
                .count,
            1
        );
        assert!(store.set_if_absent("lock", "a", MINUTE).await.unwrap());
        store.set("key", "1", MINUTE).await.unwrap();
        assert_eq!(store.get("key").await.unwrap(), Some("1".to_owned()));
        assert_eq!(
            store.get_and_delete("key").await.unwrap(),
            Some("1".to_owned())
        );
        assert!(store.delete("lock").await.unwrap());
    });
}

#[test]
fn a_failing_store_answers_the_port_with_unavailable() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = FakeKeyValueStore::failing(clock);
    let store: &dyn KeyValueStore = &store;

    assert_eq!(block_on(store.get("key")), Err(UNAVAILABLE));
}

const LIMITS: FailureLimits = FailureLimits {
    window: MINUTE,
    max_attempts: 3,
    lock_ttl: Duration::from_secs(30),
};

#[test]
fn the_failure_at_the_limit_locks_once_and_restarts_the_count() {
    let (clock, store) = store();

    assert_eq!(store.count_failure_now("count", "lock", LIMITS), Ok(false));
    assert_eq!(store.count_failure_now("count", "lock", LIMITS), Ok(false));
    assert_eq!(store.count_failure_now("count", "lock", LIMITS), Ok(true));
    assert_eq!(store.get_now("count"), Ok(None));
    assert_eq!(store.get_now("lock"), Ok(Some("1".to_owned())));

    clock.advance(Duration::from_secs(20));
    assert_eq!(store.count_failure_now("count", "lock", LIMITS), Ok(true));
    assert_eq!(store.get_now("count"), Ok(None));
    clock.advance(Duration::from_secs(10));
    assert_eq!(store.get_now("lock"), Ok(None));
    assert_eq!(store.count_failure_now("count", "lock", LIMITS), Ok(false));
}

#[test]
fn the_port_counts_failures() {
    let (_clock, store) = store();

    assert_eq!(
        block_on(store.count_failure("count", "lock", LIMITS)),
        Ok(false)
    );
}

#[test]
fn the_port_deletes_many_keys_and_counts_the_live_ones() {
    let (_clock, store) = store();
    let ttl = Duration::from_secs(60);
    store.set_now("a", "1", ttl).unwrap();
    store.set_now("b", "2", ttl).unwrap();
    let keys = ["a", "b", "missing"].map(str::to_owned);

    assert_eq!(block_on(store.delete_many(&keys)), Ok(2));
    assert_eq!(store.get_now("a"), Ok(None));
    assert_eq!(store.get_now("b"), Ok(None));
    assert_eq!(block_on(store.delete_many(&keys)), Ok(0));
}
