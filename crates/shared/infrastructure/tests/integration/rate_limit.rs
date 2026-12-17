use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_domain::port::kv::{KeyValueError, KeyValueStore as _};
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};
use shared_infrastructure::rate_limit::storage_key;
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};

use super::support::valkey_settings;

const SPEC: BucketSpec = BucketSpec {
    max_requests: 5,
    interval: Duration::from_secs(10),
};

/// A store with the bucket `key` removed, so that a test starts from nothing.
async fn store_without(key: &str) -> Arc<ValkeyStore> {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(&storage_key(key)).await.unwrap();
    store
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

#[tokio::test]
async fn the_request_after_the_last_token_is_rejected_with_the_time_to_the_next_one() {
    let key = "it:rate:exhausted";
    let store = store_without(key).await;

    for _ in 0..SPEC.max_requests {
        assert_eq!(
            store.consume(key, SPEC, at(1_000)).await,
            Ok(Consumption::Accepted)
        );
    }
    let rejected = store.consume(key, SPEC, at(1_000)).await;

    assert_eq!(
        rejected,
        Ok(Consumption::Rejected {
            retry_after: Duration::from_secs(2)
        })
    );
}

#[tokio::test]
async fn the_bucket_refills_with_the_time_passed_by_the_caller() {
    let key = "it:rate:refill";
    let store = store_without(key).await;
    for _ in 0..SPEC.max_requests {
        store.consume(key, SPEC, at(1_000)).await.unwrap();
    }

    let early = store.consume(key, SPEC, at(1_001)).await;
    let later = store.consume(key, SPEC, at(1_002)).await;
    let spent = store.consume(key, SPEC, at(1_002)).await;

    assert!(matches!(early, Ok(Consumption::Rejected { .. })));
    assert_eq!(later, Ok(Consumption::Accepted));
    assert!(matches!(spent, Ok(Consumption::Rejected { .. })));
}

#[tokio::test]
async fn a_clock_that_went_back_does_not_refill_the_bucket() {
    let key = "it:rate:clock-back";
    let store = store_without(key).await;
    for _ in 0..SPEC.max_requests {
        store.consume(key, SPEC, at(1_000)).await.unwrap();
    }

    let back = store.consume(key, SPEC, at(500)).await;

    assert!(matches!(back, Ok(Consumption::Rejected { .. })));
}

#[tokio::test]
async fn concurrent_requests_never_take_the_same_token() {
    let key = "it:rate:concurrent";
    let store = store_without(key).await;
    let spec = BucketSpec {
        max_requests: 5,
        interval: Duration::from_secs(3_600),
    };

    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let store = Arc::clone(&store);
            tokio::spawn(async move { store.consume(key, spec, at(1_000)).await })
        })
        .collect();
    let mut accepted = 0;
    for task in tasks {
        if task.await.unwrap() == Ok(Consumption::Accepted) {
            accepted += 1;
        }
    }

    assert_eq!(accepted, 5);
}

#[tokio::test]
async fn an_unused_bucket_expires_after_its_interval() {
    let key = "it:rate:expiry";
    let store = store_without(key).await;
    let spec = BucketSpec {
        max_requests: 1,
        interval: Duration::from_millis(200),
    };

    store.consume(key, spec, at(1_000)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(store.get(&storage_key(key)).await, Ok(None));
}

#[tokio::test]
async fn an_unreachable_valkey_is_unavailable_with_the_retry_hint() {
    let store = ValkeyStore::new(ValkeySettings {
        url: "redis://127.0.0.1:1".to_owned(),
        connect_timeout: Duration::from_millis(200),
        command_timeout: Duration::from_millis(200),
        retry_after: Duration::from_secs(3),
        ca_pem: None,
    })
    .unwrap();

    let answer = store.consume("it:rate:down", SPEC, at(1_000)).await;

    assert_eq!(
        answer,
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(3)
        })
    );
}
