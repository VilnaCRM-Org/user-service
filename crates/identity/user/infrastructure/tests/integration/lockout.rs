use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::valkey::ValkeyStore;
use user_domain::lockout::client_network;
use user_domain::lockout::{LockoutPolicy, LockoutStore as _};
use user_infrastructure::lockout::{
    KeyValueLockoutStore, attempts_key, generation_key, lock_key, network_attempts_key,
    network_lock_key,
};

use crate::support::{dead_valkey_settings, valkey_settings};

/// The address of the client of most tests and the key of its network.
const CLIENT: &str = "203.0.113.7";
const NETWORK: &str = "203.0.113.0/24";

const POLICY: LockoutPolicy = LockoutPolicy {
    max_attempts: 3,
    account_max_attempts: 6,
    attempt_window: Duration::from_secs(60),
    lock_duration: Duration::from_secs(30),
};

/// Removes every key of `email`.
async fn forget(store: &ValkeyStore, email: &str) {
    for key in [
        attempts_key(email),
        lock_key(email),
        generation_key(email),
        network_attempts_key(email, NETWORK, ""),
        network_lock_key(email, NETWORK, ""),
        network_attempts_key(email, &client_network("198.51.100.9"), ""),
        network_lock_key(email, &client_network("198.51.100.9"), ""),
    ] {
        store.delete(&key).await.unwrap();
    }
}

/// A lockout over the Valkey of the stack for `email`, with its keys removed.
async fn lockout(email: &str) -> (KeyValueLockoutStore, Arc<ValkeyStore>) {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    forget(&store, email).await;
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    (KeyValueLockoutStore::new(port, POLICY), store)
}

#[tokio::test]
async fn the_failure_that_reaches_the_limit_locks_and_clears_the_counter() {
    let email = "lockout-locks@example.com";
    let (lockout, store) = lockout(email).await;

    assert!(!lockout.record_failure(email, CLIENT).await.unwrap());
    assert!(!lockout.record_failure(email, CLIENT).await.unwrap());
    assert!(!lockout.is_locked(email, CLIENT).await.unwrap());
    assert!(lockout.record_failure(email, CLIENT).await.unwrap());

    assert!(lockout.is_locked(email, CLIENT).await.unwrap());
    assert!(
        store
            .get(&network_attempts_key(email, NETWORK, ""))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get(&network_lock_key(email, NETWORK, ""))
            .await
            .unwrap()
            .is_some()
    );
    assert!(store.get(&lock_key(email)).await.unwrap().is_none());
}

#[tokio::test]
async fn a_success_forgets_the_failures_of_its_network() {
    let email = "lockout-clears@example.com";
    let (lockout, store) = lockout(email).await;
    for _failure in 0..3 {
        lockout.record_failure(email, CLIENT).await.unwrap();
    }

    lockout.clear(email, CLIENT).await.unwrap();

    assert!(
        store
            .get(&network_attempts_key(email, NETWORK, ""))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn an_unreachable_valkey_fails_closed_with_the_wait_of_the_store() {
    let dead: Arc<dyn KeyValueStore> = Arc::new(ValkeyStore::new(dead_valkey_settings()).unwrap());
    let lockout = KeyValueLockoutStore::new(dead, POLICY);

    let error = lockout
        .is_locked("a@example.com", CLIENT)
        .await
        .unwrap_err();
    let failure = lockout
        .record_failure("a@example.com", CLIENT)
        .await
        .unwrap_err();

    assert!(error.retry_after > Duration::ZERO);
    assert!(failure.retry_after > Duration::ZERO);
}

#[tokio::test]
async fn twenty_five_parallel_wrong_passwords_lock_exactly_once_at_the_twentieth() {
    let email = "lockout-parallel@example.com";
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    forget(&store, email).await;
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    let lockout = Arc::new(KeyValueLockoutStore::new(port, LockoutPolicy::default()));

    let mut tasks = Vec::new();
    for _attempt in 0..25 {
        let lockout = Arc::clone(&lockout);
        tasks.push(tokio::spawn(async move {
            lockout.record_failure(email, CLIENT).await.unwrap()
        }));
    }
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.unwrap());
    }

    assert_eq!(answers.iter().filter(|locked| !**locked).count(), 19);
    assert_eq!(answers.iter().filter(|locked| **locked).count(), 6);
    assert!(
        store
            .get(&network_attempts_key(email, NETWORK, ""))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get(&network_lock_key(email, NETWORK, ""))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn failures_from_other_networks_lock_the_account_for_everyone_at_the_account_limit() {
    let email = "lockout-account@example.com";
    let (lockout, store) = lockout(email).await;
    for host in 0..5_u8 {
        let client = format!("198.51.{host}.9");
        assert!(!lockout.record_failure(email, &client).await.unwrap());
        store
            .delete(&network_attempts_key(email, &client_network(&client), ""))
            .await
            .unwrap();
    }

    assert!(lockout.record_failure(email, "198.51.100.9").await.unwrap());

    assert!(lockout.is_locked(email, CLIENT).await.unwrap());
    assert!(store.get(&lock_key(email)).await.unwrap().is_some());
    lockout.clear_account(email).await.unwrap();
    assert!(!lockout.is_locked(email, CLIENT).await.unwrap());
    forget(&store, email).await;
}
