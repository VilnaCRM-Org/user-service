use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueStore as _;
use test_support::clock::FakeClock;
use test_support::kv::{FakeKeyValueStore, RETRY_AFTER};
use user_domain::lockout::{LockoutPolicy, LockoutStore as _};

use super::{
    KeyValueLockoutStore, attempts_key, generation_key, lock_key, network_attempts_key,
    network_lock_key,
};

const EMAIL: &str = "lockout@test.com";
/// The client of most tests, and another address of its network.
const CLIENT: &str = "203.0.113.7";
const NEIGHBOUR: &str = "203.0.113.200";
/// A client of another network.
const OTHER: &str = "198.51.100.9";
const NETWORK: &str = "203.0.113.0/24";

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

async fn fail_from(store: &KeyValueLockoutStore, client: &str, times: u32) -> bool {
    let mut locked = false;
    for _attempt in 0..times {
        locked = store.record_failure(EMAIL, client).await.unwrap();
    }
    locked
}

async fn fail(store: &KeyValueLockoutStore, times: u32) -> bool {
    fail_from(store, CLIENT, times).await
}

#[test]
fn the_keys_hold_the_sha256_of_the_address() {
    assert_eq!(
        generation_key("a"),
        "signin_gen_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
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
        account_max_attempts: 9,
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
    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn the_twentieth_failure_locks_once_and_restarts_the_count() {
    let fixture = fixture();
    assert!(fail(&fixture.store, 20).await);
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    assert_eq!(
        fixture
            .kv
            .get(&network_attempts_key(EMAIL, NETWORK, ""))
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        fixture
            .kv
            .get(&network_lock_key(EMAIL, NETWORK, ""))
            .await
            .unwrap()
            .as_deref(),
        Some("1")
    );
    assert_eq!(fixture.kv.get(&lock_key(EMAIL)).await.unwrap(), None);
}

#[tokio::test]
async fn failures_during_a_lock_are_not_counted_and_do_not_extend_it() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    fixture.clock.advance(Duration::from_mins(10));
    assert!(fixture.store.record_failure(EMAIL, CLIENT).await.unwrap());
    assert_eq!(
        fixture
            .kv
            .get(&network_attempts_key(EMAIL, NETWORK, ""))
            .await
            .unwrap(),
        None
    );
    fixture.clock.advance(Duration::from_mins(5));
    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn the_lock_stands_for_fifteen_minutes() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    fixture.clock.advance(Duration::from_mins(14));
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    fixture.clock.advance(Duration::from_mins(1));
    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn the_time_left_of_a_lock_shrinks_with_the_clock() {
    let fixture = fixture();
    let unlocked = fixture.store.lock_remaining(EMAIL, CLIENT).await.unwrap();
    fail(&fixture.store, 20).await;
    fixture.clock.advance(Duration::from_mins(14));
    let last_minute = fixture.store.lock_remaining(EMAIL, CLIENT).await.unwrap();

    assert_eq!(unlocked, Duration::ZERO);
    assert_eq!(last_minute, Duration::from_mins(1));
}

#[tokio::test]
async fn failures_inside_the_window_add_up() {
    let fixture = fixture();
    fail(&fixture.store, 19).await;
    fixture.clock.advance(Duration::from_mins(59));
    assert!(fixture.store.record_failure(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn the_count_restarts_after_the_window() {
    let fixture = fixture();
    fail(&fixture.store, 19).await;
    fixture.clock.advance(Duration::from_mins(61));
    assert!(!fixture.store.record_failure(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn a_success_clears_the_count_of_its_network_and_not_the_lock() {
    let fixture = fixture();
    fail(&fixture.store, 15).await;
    fixture.store.clear(EMAIL, NEIGHBOUR).await.unwrap();
    assert!(!fail(&fixture.store, 10).await);

    fail(&fixture.store, 10).await;
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    fixture.store.clear(EMAIL, CLIENT).await.unwrap();
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn a_success_leaves_the_count_of_the_whole_account() {
    let fixture = fixture();
    fail(&fixture.store, 10).await;
    fixture.store.clear(EMAIL, CLIENT).await.unwrap();
    assert_eq!(
        fixture
            .kv
            .get(&attempts_key(EMAIL))
            .await
            .unwrap()
            .as_deref(),
        Some("10")
    );
}

#[tokio::test]
async fn an_account_is_locked_on_its_own() {
    let fixture = fixture();
    fail(&fixture.store, 20).await;
    assert!(
        !fixture
            .store
            .is_locked("other@test.com", CLIENT)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn an_unavailable_store_refuses_every_operation_with_the_retry_hint() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let store = KeyValueLockoutStore::new(
        Arc::new(FakeKeyValueStore::failing(clock)),
        LockoutPolicy::default(),
    );
    assert_eq!(
        store
            .is_locked(EMAIL, CLIENT)
            .await
            .unwrap_err()
            .retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store
            .record_failure(EMAIL, CLIENT)
            .await
            .unwrap_err()
            .retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store.clear(EMAIL, CLIENT).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store
            .lock_remaining(EMAIL, CLIENT)
            .await
            .unwrap_err()
            .retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        store.clear_account(EMAIL).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
}

#[tokio::test]
async fn the_lock_of_a_network_covers_its_addresses_and_no_other_network() {
    let fixture = fixture();
    assert!(fail(&fixture.store, 20).await);
    assert!(fixture.store.is_locked(EMAIL, NEIGHBOUR).await.unwrap());
    assert!(!fixture.store.is_locked(EMAIL, OTHER).await.unwrap());
}

#[tokio::test]
async fn a_guesser_from_one_network_cannot_lock_the_account_for_another() {
    let fixture = fixture();
    fail_from(&fixture.store, OTHER, 19).await;
    assert!(fail_from(&fixture.store, OTHER, 1).await);

    assert!(fixture.store.is_locked(EMAIL, OTHER).await.unwrap());
    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    assert!(!fail(&fixture.store, 1).await);
}

#[tokio::test]
async fn failures_from_many_networks_lock_the_account_for_everyone_at_the_account_limit() {
    let fixture = fixture();
    for host in 0..99_u8 {
        let client = format!("10.{}.{}.1", host / 20, host % 20);
        assert!(!fail_from(&fixture.store, &client, 1).await);
    }
    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());

    assert!(fail_from(&fixture.store, "192.0.2.1", 1).await);

    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    assert!(fixture.store.is_locked(EMAIL, "172.16.0.1").await.unwrap());
    assert_eq!(
        fixture.kv.get(&attempts_key(EMAIL)).await.unwrap(),
        None,
        "the count of the account restarts when it locks"
    );
}

#[tokio::test]
async fn an_address_in_the_ipv6_form_counts_for_its_ipv4_network() {
    let fixture = fixture();
    fail_from(&fixture.store, "::ffff:203.0.113.7", 20).await;
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
}

#[tokio::test]
async fn clearing_the_account_forgets_the_locks_of_every_network() {
    let fixture = fixture();
    fail_from(&fixture.store, CLIENT, 20).await;
    fail_from(&fixture.store, OTHER, 20).await;
    assert!(fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());

    fixture.store.clear_account(EMAIL).await.unwrap();

    assert!(!fixture.store.is_locked(EMAIL, CLIENT).await.unwrap());
    assert!(!fixture.store.is_locked(EMAIL, OTHER).await.unwrap());
    assert!(!fail_from(&fixture.store, CLIENT, 19).await);
    assert!(fail_from(&fixture.store, CLIENT, 1).await);
}

#[tokio::test]
async fn the_generation_moves_with_every_reset_and_lives_as_long_as_the_longest_key() {
    let fixture = fixture();

    fixture.store.clear_account(EMAIL).await.unwrap();
    fixture.store.clear_account(EMAIL).await.unwrap();

    assert_eq!(
        fixture
            .kv
            .get(&generation_key(EMAIL))
            .await
            .unwrap()
            .as_deref(),
        Some("2")
    );
    fixture.clock.advance(Duration::from_mins(59));
    assert!(
        fixture
            .kv
            .get(&generation_key(EMAIL))
            .await
            .unwrap()
            .is_some()
    );
    fixture.clock.advance(Duration::from_mins(2));
    assert!(
        fixture
            .kv
            .get(&generation_key(EMAIL))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_generation_that_is_not_a_number_starts_over() {
    let fixture = fixture();
    fixture
        .kv
        .set(&generation_key(EMAIL), "garbage", Duration::from_mins(5))
        .await
        .unwrap();

    fixture.store.clear_account(EMAIL).await.unwrap();

    assert_eq!(
        fixture
            .kv
            .get(&generation_key(EMAIL))
            .await
            .unwrap()
            .as_deref(),
        Some("1")
    );
}

#[tokio::test]
async fn clearing_the_account_forgets_its_count_and_its_lock_for_everyone() {
    let fixture = fixture();
    for host in 0..100_u8 {
        let client = format!("10.{}.{}.1", host / 20, host % 20);
        fail_from(&fixture.store, &client, 1).await;
    }
    assert!(fixture.store.is_locked(EMAIL, OTHER).await.unwrap());

    fixture.store.clear_account(EMAIL).await.unwrap();

    assert!(!fixture.store.is_locked(EMAIL, OTHER).await.unwrap());
}

#[test]
fn the_network_keys_differ_by_address_and_by_network() {
    assert_ne!(
        network_attempts_key("a", NETWORK, ""),
        network_attempts_key("a", "198.51.100.0/24", "")
    );
    assert_ne!(
        network_attempts_key("a", NETWORK, ""),
        network_attempts_key("b", NETWORK, "")
    );
    assert!(network_attempts_key("a", NETWORK, "").starts_with("signin_net_lockout_"));
    assert!(network_lock_key("a", NETWORK, "").starts_with("signin_net_lock_"));
    assert_ne!(network_lock_key("a", NETWORK, ""), lock_key("a"));
}

#[tokio::test]
async fn the_lock_of_the_whole_account_has_a_time_left_for_a_network_that_is_not_locked() {
    let fixture = fixture();
    for host in 0..5_u8 {
        fail_from(&fixture.store, &format!("198.51.{host}.9"), 20).await;
    }
    fixture.clock.advance(Duration::from_mins(5));

    let left = fixture.store.lock_remaining(EMAIL, CLIENT).await.unwrap();

    assert_eq!(left, Duration::from_mins(10));
}
