use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::kv::{FailureLimits, KeyValueError, KeyValueStore as _};
use shared_infrastructure::valkey::ValkeyStore;

use super::support::valkey_settings;

const MINUTE: Duration = Duration::from_secs(60);
const WRITERS: usize = 8;

/// A store with the key `key` removed, so that a test starts from nothing.
async fn store_without(key: &str) -> Arc<ValkeyStore> {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(key).await.unwrap();
    store
}

#[tokio::test]
async fn the_counter_counts_inside_a_window_and_never_extends_it() {
    let key = "it:valkey:window";
    let store = store_without(key).await;

    let first = store
        .increment_with_window(key, Duration::from_secs(30))
        .await
        .unwrap();
    let second = store.increment_with_window(key, MINUTE).await.unwrap();

    assert_eq!(first.count, 1);
    assert_eq!(second.count, 2);
    assert!(first.expires_in <= Duration::from_secs(30));
    assert!(second.expires_in <= first.expires_in);
    assert!(second.expires_in > Duration::ZERO);
}

#[tokio::test]
async fn the_counter_starts_over_after_its_window() {
    let key = "it:valkey:window-over";
    let store = store_without(key).await;
    let window = Duration::from_millis(150);

    store.increment_with_window(key, window).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let again = store.increment_with_window(key, window).await.unwrap();

    assert_eq!(again.count, 1);
}

#[tokio::test]
async fn a_counter_that_lost_its_expiry_gets_the_window_again() {
    let key = "it:valkey:persisted";
    let store = store_without(key).await;
    store.set(key, "5", MINUTE).await.unwrap();
    persist(key).await;

    let window = store.increment_with_window(key, MINUTE).await.unwrap();

    assert_eq!(window.count, 6);
    assert!(window.expires_in > Duration::ZERO);
}

/// Removes the expiry of `key` through a second connection of the stack.
async fn persist(key: &str) {
    let client = redis::Client::open(super::support::valkey_url()).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let persisted: i64 = redis::cmd("PERSIST")
        .arg(key)
        .query_async(&mut connection)
        .await
        .unwrap();
    assert_eq!(persisted, 1);
}

#[tokio::test]
async fn parallel_increments_each_get_their_own_count() {
    let key = "it:valkey:parallel";
    let store = store_without(key).await;

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store
                .increment_with_window(key, MINUTE)
                .await
                .unwrap()
                .count
        }));
    }
    let mut counts = Vec::new();
    for task in tasks {
        counts.push(task.await.unwrap());
    }
    counts.sort_unstable();

    assert_eq!(counts, (1..=8).collect::<Vec<u64>>());
}

#[tokio::test]
async fn set_if_absent_stores_once_and_never_refreshes_the_ttl() {
    let key = "it:valkey:nx";
    let store = store_without(key).await;

    assert!(
        store
            .set_if_absent(key, "a", Duration::from_millis(500))
            .await
            .unwrap()
    );
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!store.set_if_absent(key, "b", MINUTE).await.unwrap());
    assert_eq!(store.get(key).await.unwrap(), Some("a".to_owned()));
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(store.get(key).await.unwrap(), None);
}

#[tokio::test]
async fn parallel_set_if_absent_has_one_winner() {
    let key = "it:valkey:nx-parallel";
    let store = store_without(key).await;

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.set_if_absent(key, "x", MINUTE).await.unwrap()
        }));
    }
    let mut winners = 0_u32;
    for task in tasks {
        winners += u32::from(task.await.unwrap());
    }

    assert_eq!(winners, 1);
}

#[tokio::test]
async fn a_value_is_set_read_and_deleted() {
    let key = "it:valkey:value";
    let store = store_without(key).await;

    store.set(key, "{\"a\":1}", MINUTE).await.unwrap();
    assert_eq!(store.get(key).await.unwrap(), Some("{\"a\":1}".to_owned()));
    store.set(key, "2", MINUTE).await.unwrap();
    assert_eq!(store.get(key).await.unwrap(), Some("2".to_owned()));

    assert!(store.delete(key).await.unwrap());
    assert!(!store.delete(key).await.unwrap());
    assert_eq!(store.get(key).await.unwrap(), None);
}

#[tokio::test]
async fn parallel_get_and_delete_hands_the_value_to_one_caller() {
    let key = "it:valkey:take";
    let store = store_without(key).await;
    store.set(key, "once", MINUTE).await.unwrap();

    let mut tasks = Vec::new();
    for _writer in 0..WRITERS {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.get_and_delete(key).await.unwrap()
        }));
    }
    let mut taken = Vec::new();
    for task in tasks {
        taken.extend(task.await.unwrap());
    }

    assert_eq!(taken, vec!["once".to_owned()]);
}

#[tokio::test]
async fn a_failed_command_is_unavailable_and_the_next_call_reconnects() {
    let key = "it:valkey:rejected";
    let store = store_without(key).await;

    let rejected = store.set(key, "v", Duration::MAX).await;
    let after = store.set(key, "v", MINUTE).await;

    assert_eq!(
        rejected,
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(1)
        })
    );
    assert_eq!(after, Ok(()));
}

const FAILURES: FailureLimits = FailureLimits {
    window: MINUTE,
    max_attempts: 5,
    lock_ttl: Duration::from_secs(30),
};

#[tokio::test]
async fn parallel_failures_lock_once_and_never_count_past_the_limit() {
    let (counter, lock) = ("it:valkey:failures", "it:valkey:failures-lock");
    let store = store_without(counter).await;
    store.delete(lock).await.unwrap();

    let mut tasks = Vec::new();
    for _failure in 0..20 {
        let store = Arc::clone(&store);
        tasks.push(tokio::spawn(async move {
            store.count_failure(counter, lock, FAILURES).await.unwrap()
        }));
    }
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.unwrap());
    }

    assert_eq!(answers.iter().filter(|locked| !**locked).count(), 4);
    assert_eq!(answers.iter().filter(|locked| **locked).count(), 16);
    assert_eq!(store.get(counter).await.unwrap(), None);
    assert_eq!(store.get(lock).await.unwrap(), Some("1".to_owned()));
}
