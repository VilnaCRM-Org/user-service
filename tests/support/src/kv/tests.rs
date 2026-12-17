use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::{FakeKeyValueStore, Unavailable};
use crate::clock::FakeClock;

const MINUTE: Duration = Duration::from_secs(60);

fn store() -> (Arc<FakeClock>, FakeKeyValueStore) {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock));
    (clock, store)
}

#[test]
fn a_value_is_read_back_until_its_ttl_passes() {
    let (clock, store) = store();
    store.set("key", "{\"a\":1}", MINUTE).unwrap();

    assert_eq!(store.get("key").unwrap(), Some("{\"a\":1}".to_owned()));
    clock.advance(Duration::from_secs(59));
    assert_eq!(store.get("key").unwrap(), Some("{\"a\":1}".to_owned()));
    clock.advance(Duration::from_secs(1));
    assert_eq!(store.get("key").unwrap(), None);
}

#[test]
fn set_replaces_the_value_and_restarts_the_ttl() {
    let (clock, store) = store();
    store.set("key", "1", MINUTE).unwrap();
    clock.advance_minutes(1);
    store.set("key", "2", MINUTE).unwrap();
    clock.advance(Duration::from_secs(30));

    assert_eq!(store.get("key").unwrap(), Some("2".to_owned()));
}

#[test]
fn the_counter_counts_inside_a_window_and_starts_over_after_it() {
    let (clock, store) = store();

    assert_eq!(store.increment_with_window("hits", MINUTE).unwrap(), 1);
    clock.advance(Duration::from_secs(40));
    assert_eq!(store.increment_with_window("hits", MINUTE).unwrap(), 2);
    clock.advance(Duration::from_secs(40));
    assert_eq!(store.increment_with_window("hits", MINUTE).unwrap(), 1);
}

#[test]
fn the_counter_continues_a_non_numeric_value_from_zero() {
    let (_clock, store) = store();
    store.set("hits", "text", MINUTE).unwrap();

    assert_eq!(store.increment_with_window("hits", MINUTE).unwrap(), 1);
}

#[test]
fn set_if_absent_stores_once() {
    let (clock, store) = store();

    assert!(store.set_if_absent("lock", "a", MINUTE).unwrap());
    assert!(!store.set_if_absent("lock", "b", MINUTE).unwrap());
    assert_eq!(store.get("lock").unwrap(), Some("a".to_owned()));
    clock.advance_minutes(1);
    assert!(store.set_if_absent("lock", "c", MINUTE).unwrap());
}

#[test]
fn get_and_delete_takes_the_value_once() {
    let (_clock, store) = store();
    store.set("once", "true", MINUTE).unwrap();

    assert_eq!(
        store.get_and_delete("once").unwrap(),
        Some("true".to_owned())
    );
    assert_eq!(store.get_and_delete("once").unwrap(), None);
}

#[test]
fn delete_tells_whether_a_value_was_there() {
    let (_clock, store) = store();
    store.set("key", "1", MINUTE).unwrap();

    assert!(store.delete("key").unwrap());
    assert!(!store.delete("key").unwrap());
}

#[test]
fn a_ttl_past_the_end_of_time_still_stores() {
    let (_clock, store) = store();

    store
        .set("key", "1", Duration::from_secs(u64::MAX))
        .unwrap();

    assert_eq!(store.get("key").unwrap(), Some("1".to_owned()));
}

#[test]
fn a_failing_store_answers_unavailable_to_every_operation() {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = FakeKeyValueStore::failing(clock);

    assert_eq!(store.get("key"), Err(Unavailable));
    assert_eq!(store.set("key", "1", MINUTE), Err(Unavailable));
    assert_eq!(store.set_if_absent("key", "1", MINUTE), Err(Unavailable));
    assert_eq!(store.increment_with_window("key", MINUTE), Err(Unavailable));
    assert_eq!(store.get_and_delete("key"), Err(Unavailable));
    assert_eq!(store.delete("key"), Err(Unavailable));
    assert_eq!(
        Unavailable.to_string(),
        "the key-value store is unavailable"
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

    store.set("key", "1", MINUTE).unwrap();

    assert_eq!(store.get("key").unwrap(), Some("1".to_owned()));
}
