use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::valkey::ValkeyStore;
use user_domain::lockout::{LockoutPolicy, LockoutStore as _};
use user_infrastructure::lockout::{KeyValueLockoutStore, attempts_key, lock_key};

use crate::support::{dead_valkey_settings, valkey_settings};

const POLICY: LockoutPolicy = LockoutPolicy {
    max_attempts: 3,
    attempt_window: Duration::from_secs(60),
    lock_duration: Duration::from_secs(30),
};

/// A lockout over the Valkey of the stack for `email`, with its keys removed.
async fn lockout(email: &str) -> (KeyValueLockoutStore, Arc<ValkeyStore>) {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(&attempts_key(email)).await.unwrap();
    store.delete(&lock_key(email)).await.unwrap();
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    (KeyValueLockoutStore::new(port, POLICY), store)
}

#[tokio::test]
async fn the_failure_that_reaches_the_limit_locks_and_clears_the_counter() {
    let email = "lockout-locks@example.com";
    let (lockout, store) = lockout(email).await;

    assert!(!lockout.record_failure(email).await.unwrap());
    assert!(!lockout.record_failure(email).await.unwrap());
    assert!(!lockout.is_locked(email).await.unwrap());
    assert!(lockout.record_failure(email).await.unwrap());

    assert!(lockout.is_locked(email).await.unwrap());
    assert!(store.get(&attempts_key(email)).await.unwrap().is_none());
    assert!(store.get(&lock_key(email)).await.unwrap().is_some());
}

#[tokio::test]
async fn a_success_forgets_the_failures_and_the_lock() {
    let email = "lockout-clears@example.com";
    let (lockout, store) = lockout(email).await;
    for _failure in 0..3 {
        lockout.record_failure(email).await.unwrap();
    }

    lockout.clear(email).await.unwrap();

    assert!(!lockout.is_locked(email).await.unwrap());
    assert!(store.get(&attempts_key(email)).await.unwrap().is_none());
}

#[tokio::test]
async fn an_unreachable_valkey_fails_closed_with_the_wait_of_the_store() {
    let dead: Arc<dyn KeyValueStore> = Arc::new(ValkeyStore::new(dead_valkey_settings()).unwrap());
    let lockout = KeyValueLockoutStore::new(dead, POLICY);

    let error = lockout.is_locked("a@example.com").await.unwrap_err();
    let failure = lockout.record_failure("a@example.com").await.unwrap_err();

    assert!(error.retry_after > Duration::ZERO);
    assert!(failure.retry_after > Duration::ZERO);
}

#[tokio::test]
async fn twenty_five_parallel_wrong_passwords_lock_exactly_once_at_the_twentieth() {
    let email = "lockout-parallel@example.com";
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(&attempts_key(email)).await.unwrap();
    store.delete(&lock_key(email)).await.unwrap();
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    let lockout = Arc::new(KeyValueLockoutStore::new(port, LockoutPolicy::default()));

    let mut tasks = Vec::new();
    for _attempt in 0..25 {
        let lockout = Arc::clone(&lockout);
        tasks.push(tokio::spawn(async move {
            lockout.record_failure(email).await.unwrap()
        }));
    }
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.unwrap());
    }

    assert_eq!(answers.iter().filter(|locked| !**locked).count(), 19);
    assert_eq!(answers.iter().filter(|locked| **locked).count(), 6);
    assert!(store.get(&attempts_key(email)).await.unwrap().is_none());
    assert!(store.get(&lock_key(email)).await.unwrap().is_some());
}
