use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::Clock;
use shared_domain::port::kv::KeyValueStore as _;
use test_support::clock::FakeClock;
use test_support::kv::{FakeKeyValueStore, RETRY_AFTER};
use user_domain::lockout::second_factor::{
    FailureOutcome, SecondFactorGuard as _, SecondFactorPolicy,
};

use super::{KeyValueSecondFactorGuard, failures_key, lock_key, notice_key};

const USER: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";

struct Fixture {
    clock: Arc<FakeClock>,
    kv: Arc<FakeKeyValueStore>,
    guard: KeyValueSecondFactorGuard,
}

fn fixture() -> Fixture {
    fixture_of(SecondFactorPolicy::default())
}

fn fixture_of(policy: SecondFactorPolicy) -> Fixture {
    let clock = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000))
            .unwrap(),
    ));
    let shared: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    let kv = Arc::new(FakeKeyValueStore::new(shared));
    let guard = KeyValueSecondFactorGuard::new(Arc::<FakeKeyValueStore>::clone(&kv), policy);
    Fixture { clock, kv, guard }
}

async fn fail(guard: &KeyValueSecondFactorGuard, times: u32) -> FailureOutcome {
    let mut outcome = FailureOutcome::Counted;
    for _attempt in 0..times {
        outcome = guard.record_failure(USER).await.unwrap();
    }
    outcome
}

#[test]
fn the_keys_hold_the_sha256_of_the_account() {
    assert_eq!(
        failures_key("a"),
        "two_factor_failures_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
    assert_eq!(
        lock_key("a"),
        "two_factor_lock_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
    assert_eq!(
        notice_key("a"),
        "two_factor_lock_notice_ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
}

#[tokio::test]
async fn the_guard_reports_the_policy_that_it_was_given_and_locks_by_it() {
    let policy = SecondFactorPolicy {
        max_failures: 2,
        window: Duration::from_mins(3),
    };
    let fixture = fixture_of(policy);

    assert_ne!(policy, SecondFactorPolicy::default());
    assert_eq!(fixture.guard.policy(), policy);
    assert_eq!(fail(&fixture.guard, 1).await, FailureOutcome::Counted);
    assert_eq!(
        fail(&fixture.guard, 1).await,
        FailureOutcome::Locked { fresh: true }
    );
    fixture.clock.advance(Duration::from_mins(3));
    assert!(!fixture.guard.is_locked(USER).await.unwrap());
}

#[tokio::test]
async fn nine_wrong_codes_do_not_lock() {
    let fixture = fixture();

    assert_eq!(fail(&fixture.guard, 9).await, FailureOutcome::Counted);
    assert!(!fixture.guard.is_locked(USER).await.unwrap());
}

#[tokio::test]
async fn the_tenth_wrong_code_locks_and_is_the_one_that_tells_the_owner() {
    let fixture = fixture();

    assert_eq!(
        fail(&fixture.guard, 10).await,
        FailureOutcome::Locked { fresh: true }
    );

    assert!(fixture.guard.is_locked(USER).await.unwrap());
    assert!(fixture.kv.get(&failures_key(USER)).await.unwrap().is_none());
    assert!(fixture.kv.get(&notice_key(USER)).await.unwrap().is_some());
}

#[tokio::test]
async fn a_failure_that_races_the_lock_does_not_tell_the_owner_again() {
    let fixture = fixture();
    fail(&fixture.guard, 10).await;

    assert_eq!(
        fixture.guard.record_failure(USER).await.unwrap(),
        FailureOutcome::Locked { fresh: false }
    );
}

#[tokio::test]
async fn the_lock_stands_for_the_window_and_then_opens_with_a_fresh_count() {
    let fixture = fixture();
    fail(&fixture.guard, 10).await;

    fixture.clock.advance(Duration::from_mins(14));
    assert!(fixture.guard.is_locked(USER).await.unwrap());
    fixture.clock.advance(Duration::from_mins(1));
    assert!(!fixture.guard.is_locked(USER).await.unwrap());
    assert_eq!(fail(&fixture.guard, 1).await, FailureOutcome::Counted);
    assert_eq!(
        fail(&fixture.guard, 9).await,
        FailureOutcome::Locked { fresh: true }
    );
}

#[tokio::test]
async fn the_count_restarts_after_the_window() {
    let fixture = fixture();
    fail(&fixture.guard, 9).await;
    fixture.clock.advance(Duration::from_mins(16));

    assert_eq!(fail(&fixture.guard, 1).await, FailureOutcome::Counted);
}

#[tokio::test]
async fn a_correct_code_forgets_the_count() {
    let fixture = fixture();
    fail(&fixture.guard, 9).await;

    fixture.guard.clear(USER).await.unwrap();

    assert_eq!(fail(&fixture.guard, 9).await, FailureOutcome::Counted);
}

#[tokio::test]
async fn the_count_of_one_account_never_locks_another() {
    let fixture = fixture();
    fail(&fixture.guard, 10).await;

    assert!(!fixture.guard.is_locked("another").await.unwrap());
}

#[tokio::test]
async fn an_unavailable_store_refuses_every_operation_with_the_retry_hint() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    let guard = KeyValueSecondFactorGuard::new(
        Arc::new(FakeKeyValueStore::failing(clock)),
        SecondFactorPolicy::default(),
    );

    assert_eq!(
        guard.is_locked(USER).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        guard.record_failure(USER).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
    assert_eq!(
        guard.clear(USER).await.unwrap_err().retry_after,
        RETRY_AFTER
    );
}
