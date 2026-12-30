use std::sync::Arc;
use std::time::Duration;

use shared_domain::breaker::OPEN_DURATION;
use shared_domain::port::kv::{FailureLimits, KeyValueStore as _};
use tokio::time::timeout;

use super::super::doubles::{COMMAND, CONNECT, Mode, Pair, Switch};
use super::super::standby::StoreUse;
use super::{FallbackKeyValue, REMOVE_LATER, REMOVING, REMOVING_TTL, Removal};

const TTL: Duration = Duration::from_mins(15);
const LIMITS: FailureLimits = FailureLimits {
    window: TTL,
    max_attempts: 3,
    lock_ttl: TTL,
};

fn store(pair: &Pair, purpose: StoreUse) -> FallbackKeyValue {
    FallbackKeyValue::new(
        (
            Arc::<Switch>::clone(&pair.valkey),
            Arc::<Switch>::clone(&pair.database),
        ),
        Arc::clone(&pair.guard),
        pair.metrics(),
        purpose,
        Duration::from_hours(1),
    )
}

async fn fail(store: &FallbackKeyValue, times: usize) -> bool {
    let mut locked = false;
    for _ in 0..times {
        locked = store.count_failure("count", "lock", LIMITS).await.unwrap();
    }
    locked
}

/// Brings Valkey back and lets the next call be the probe.
async fn back(pair: &Pair) {
    pair.valkey.turn(Mode::Up);
    tokio::time::advance(OPEN_DURATION).await;
}

#[tokio::test(start_paused = true)]
async fn the_failures_are_counted_in_valkey_while_it_answers() {
    let pair = Pair::new();

    assert!(!fail(&store(&pair, StoreUse::Lockout), 2).await);

    assert_eq!(
        pair.valkey.held.get_now("count").unwrap().as_deref(),
        Some("2")
    );
    assert_eq!(pair.database.held.get_now("count").unwrap(), None);
}

#[tokio::test(start_paused = true)]
async fn without_valkey_the_database_locks_at_the_limit() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey.turn(Mode::Down);

    assert!(!fail(&store, 2).await);
    assert_eq!(store.get("lock").await.unwrap(), None);
    assert!(fail(&store, 1).await);

    assert_eq!(store.get("lock").await.unwrap().as_deref(), Some("1"));
    assert_eq!(store.expires_in("lock").await.unwrap(), Some(TTL));
}

#[tokio::test(start_paused = true)]
async fn a_lock_of_the_database_holds_when_valkey_is_back() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey.turn(Mode::Down);
    fail(&store, 3).await;
    back(&pair).await;

    assert_eq!(store.get("lock").await.unwrap().as_deref(), Some("1"));
    assert_eq!(store.expires_in("lock").await.unwrap(), Some(TTL));
}

#[tokio::test(start_paused = true)]
async fn a_failure_whose_answer_was_lost_is_counted_again() {
    let pair = Pair::new();
    pair.valkey.turn(Mode::Mute);

    fail(&store(&pair, StoreUse::SecondFactor), 1).await;

    for held in [&pair.valkey.held, &pair.database.held] {
        assert_eq!(held.get_now("count").unwrap().as_deref(), Some("1"));
    }
    assert_eq!(
        pair.sample(r#"user_service_store_fallback_total{use="second_factor",outcome="served"}"#),
        "1"
    );
}

#[tokio::test(start_paused = true)]
async fn a_removal_clears_both_stores() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    for held in [&pair.valkey.held, &pair.database.held] {
        held.set_now("lock", "1", TTL).unwrap();
    }

    assert!(store.delete("lock").await.unwrap());

    assert_eq!(store.get("lock").await.unwrap(), None);
    assert_eq!(store.delete_many(&["lock".to_owned()]).await.unwrap(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_removal_that_valkey_missed_is_made_good_when_it_is_back() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    fail(&store, 3).await;
    pair.valkey.turn(Mode::Down);
    store.delete("lock").await.unwrap();
    back(&pair).await;

    assert_eq!(store.get("lock").await.unwrap(), None);

    assert_eq!(pair.valkey.held.get_now("lock").unwrap(), None);
    assert!(fail(&store, 3).await, "a new lock is not removed again");
    assert!(store.get("lock").await.unwrap().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_count_that_valkey_could_not_forget_does_not_add_to_the_next_one() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    fail(&store, 2).await;
    pair.valkey.turn(Mode::Down);
    store.delete("count").await.unwrap();
    back(&pair).await;

    assert!(!fail(&store, 2).await);
}

#[tokio::test(start_paused = true)]
async fn a_removal_stays_due_while_valkey_fails() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    fail(&store, 2).await;
    pair.valkey.turn(Mode::Down);
    store.delete("count").await.unwrap();
    fail(&store, 1).await;
    back(&pair).await;

    assert!(!fail(&store, 2).await);
}

#[tokio::test(start_paused = true)]
async fn a_generation_is_written_to_both_stores_and_the_greater_one_counts() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    store.set("generation", "9", TTL).await.unwrap();
    pair.valkey.turn(Mode::Down);
    assert_eq!(store.get("generation").await.unwrap().as_deref(), Some("9"));

    store.set("generation", "10", TTL).await.unwrap();
    back(&pair).await;

    assert_eq!(
        store.get("generation").await.unwrap().as_deref(),
        Some("10")
    );
}

#[tokio::test(start_paused = true)]
async fn a_state_is_consumed_once_wherever_it_was_written() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::SocialState);
    store.set("before", "a", TTL).await.unwrap();
    assert_eq!(pair.database.calls(), 0);
    pair.valkey.turn(Mode::Mute);
    store.set("lost", "b", TTL).await.unwrap();
    pair.valkey.turn(Mode::Down);
    store.set("during", "c", TTL).await.unwrap();

    assert_eq!(
        store.get_and_delete("lost").await.unwrap().as_deref(),
        Some("b")
    );
    back(&pair).await;

    assert_eq!(
        store.get_and_delete("lost").await.unwrap(),
        None,
        "Valkey still had it"
    );
    for (key, value) in [("before", "a"), ("during", "c")] {
        assert_eq!(
            store.get_and_delete(key).await.unwrap().as_deref(),
            Some(value)
        );
        assert_eq!(store.get_and_delete(key).await.unwrap(), None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_marker_and_a_window_move_to_the_database_too() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::SecondFactor);
    assert!(store.set_if_absent("notice", "1", TTL).await.unwrap());
    assert_eq!(
        store.increment_with_window("n", TTL).await.unwrap().count,
        1
    );
    pair.valkey.turn(Mode::Down);

    assert!(store.set_if_absent("notice", "1", TTL).await.unwrap());
    assert!(!store.set_if_absent("notice", "1", TTL).await.unwrap());
    assert_eq!(
        store.increment_with_window("n", TTL).await.unwrap().count,
        1
    );
}

#[tokio::test(start_paused = true)]
async fn without_the_database_a_lock_is_never_taken_for_absent() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.database.turn(Mode::Down);

    assert!(store.get("lock").await.is_err());
    assert!(store.count_failure("count", "lock", LIMITS).await.is_err());
    assert!(store.delete("count").await.is_err());
    assert!(store.get_and_delete("state").await.is_err());

    assert_eq!(
        pair.sample(r#"user_service_store_fallback_total{use="lockout",outcome="failed"}"#),
        "4"
    );
}

/// A reset that Valkey missed, and a Valkey that is back but whose breaker is still closed.
async fn missed_reset(pair: &Pair, store: &FallbackKeyValue) {
    fail(store, 2).await;
    pair.valkey.turn(Mode::Down);
    store.delete("count").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_failure_is_counted_in_the_database_while_a_removal_is_due() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    missed_reset(&pair, &store).await;
    pair.valkey.fail_next(1);

    assert!(!fail(&store, 1).await);

    assert_eq!(
        pair.valkey.held.get_now("count").unwrap().as_deref(),
        Some("2"),
        "the next removal would take a new count with it"
    );
    assert_eq!(
        pair.database.held.get_now("count").unwrap().as_deref(),
        Some("1")
    );
}

#[tokio::test(start_paused = true)]
async fn another_process_that_removes_is_waited_for_and_loses_no_failure() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    missed_reset(&pair, &store).await;
    pair.valkey.turn(Mode::Up);
    let claim = format!("{REMOVING}count");
    pair.database
        .held
        .set_now(&claim, "1", REMOVING_TTL)
        .unwrap();

    fail(&store, 1).await;

    assert_eq!(
        pair.database.held.get_now("count").unwrap().as_deref(),
        Some("1")
    );
}

#[tokio::test(start_paused = true)]
async fn a_removal_that_another_process_has_just_finished_is_not_repeated() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    fail(&store, 1).await;

    let removal = store.remove_noted("count", "no note").await.unwrap();

    assert_eq!(removal, Removal::Done);
    assert_eq!(
        pair.valkey.held.get_now("count").unwrap().as_deref(),
        Some("1")
    );
}

#[tokio::test(start_paused = true)]
async fn a_request_that_is_dropped_while_it_removes_leaves_the_note() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    missed_reset(&pair, &store).await;
    pair.valkey.turn(Mode::Hang);

    timeout(COMMAND, store.catch_up("count")).await.unwrap_err();

    let note = format!("{REMOVE_LATER}count");
    assert!(pair.database.held.get_now(&note).unwrap().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_lock_of_valkey_holds_when_a_read_of_it_is_lost() {
    for purpose in [StoreUse::Lockout, StoreUse::SecondFactor] {
        let pair = Pair::new();
        let store = store(&pair, purpose);
        assert!(fail(&store, 3).await);

        pair.valkey.fail_next(1);
        assert!(store.get("lock").await.unwrap().is_some());
        pair.valkey.fail_next(1);
        assert_eq!(store.expires_in("lock").await.unwrap(), Some(TTL));

        pair.open().await;
        assert!(store.get("lock").await.unwrap().is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn a_lock_that_already_stands_is_copied_for_the_time_that_is_left() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    let left = Duration::from_mins(2);
    pair.valkey.held.set_now("lock", "1", left).unwrap();

    assert!(fail(&store, 1).await);

    let copied = pair.database.held.expires_in_now("lock").unwrap();
    assert_eq!(copied, Some(left));
    store.delete("lock").await.unwrap();
    assert_eq!(store.get("lock").await.unwrap(), None);
    pair.open().await;
    assert_eq!(store.get("lock").await.unwrap(), None);
}

#[tokio::test(start_paused = true)]
async fn the_copy_of_a_lock_stays_when_another_failure_meets_the_lock() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    assert!(fail(&store, 3).await);
    let first = copied(&pair);

    assert!(fail(&store, 1).await);

    assert!(first.is_some());
    assert_eq!(copied(&pair), first);
}

#[tokio::test(start_paused = true)]
async fn a_lock_whose_time_valkey_does_not_say_is_copied_for_all_of_it() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey
        .held
        .set_now("lock", "1", Duration::from_mins(2))
        .unwrap();
    pair.valkey.fail_after(1);

    assert!(fail(&store, 1).await);

    let copied = pair.database.held.expires_in_now("lock").unwrap();
    assert_eq!(copied, Some(TTL));
}

#[tokio::test(start_paused = true)]
async fn a_lock_that_cannot_be_copied_fails_the_use() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey.held.set_now("lock", "1", TTL).unwrap();
    pair.database.fail_after(3);

    assert!(store.count_failure("count", "lock", LIMITS).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn the_claim_of_a_removal_outlasts_the_longest_call_to_valkey() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);

    assert_eq!(
        store.removing_ttl(),
        REMOVING_TTL + CONNECT + COMMAND + COMMAND
    );
}

#[tokio::test(start_paused = true)]
async fn a_lock_that_is_gone_before_it_is_copied_is_not_brought_back() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    let limits = FailureLimits {
        max_attempts: 1,
        lock_ttl: Duration::ZERO,
        ..LIMITS
    };

    assert!(store.count_failure("count", "lock", limits).await.unwrap());

    assert_eq!(pair.database.held.get_now("lock").unwrap(), None);
}

/// The value of the lock in the database.
fn copied(pair: &Pair) -> Option<String> {
    pair.database.held.get_now("lock").unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_copy_that_comes_after_a_reset_is_withdrawn_also_when_valkey_fails() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey.held.set_now("lock", "1", TTL).unwrap();
    assert!(store.lift("lock").await.unwrap());

    pair.valkey.turn(Mode::Down);
    store.copy_lock("lock", TTL, None).await.unwrap();

    assert_eq!(copied(&pair), None);
}

#[tokio::test(start_paused = true)]
async fn a_copy_of_a_lock_that_valkey_still_has_to_remove_is_withdrawn() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    pair.valkey.held.set_now("lock", "1", TTL).unwrap();
    pair.valkey.fail_next(1);
    assert!(!store.lift("lock").await.unwrap());

    store.copy_lock("lock", TTL, None).await.unwrap();

    assert_eq!(copied(&pair), None);
}

#[tokio::test(start_paused = true)]
async fn a_new_lock_is_copied_after_a_lift_whichever_call_to_valkey_fails() {
    for works in 1..4 {
        let pair = Pair::new();
        let store = store(&pair, StoreUse::Lockout);
        store.lift("lock").await.unwrap();
        fail(&store, 2).await;
        pair.valkey.fail_after(works);

        assert!(fail(&store, 1).await);

        assert!(copied(&pair).is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_lock_of_valkey_is_copied_in_place_of_a_withdrawn_copy() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    store.lift("lock").await.unwrap();
    let left = Duration::from_mins(2);
    pair.valkey.held.set_now("lock", "1", left).unwrap();

    store.copy_lock("lock", TTL, None).await.unwrap();

    let copied = pair.database.held.expires_in_now("lock").unwrap();
    assert_eq!(copied, Some(left));
}

#[tokio::test(start_paused = true)]
async fn a_newer_lock_survives_the_withdrawal_of_an_older_copy() {
    let pair = Pair::new();
    let store = store(&pair, StoreUse::Lockout);
    store.lift("lock").await.unwrap();
    pair.valkey.turn(Mode::Down);
    pair.database.replace_before_removal("1");

    store.copy_lock("lock", TTL, None).await.unwrap();

    assert_eq!(copied(&pair).as_deref(), Some("1"));
}

#[tokio::test(start_paused = true)]
async fn a_lock_is_not_lifted_without_the_database() {
    let pair = Pair::new();
    pair.database.turn(Mode::Down);

    assert!(store(&pair, StoreUse::Lockout).lift("lock").await.is_err());
}
