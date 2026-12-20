use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::rate_limit::{BucketSpec, Rejection, TokenBucketStore as _};

use super::{answer, seconds, storage_key};
use crate::valkey::{ValkeySettings, ValkeyStore};

#[test]
fn the_script_answer_is_no_refusal_or_the_empty_bucket_with_a_wait_in_milliseconds() {
    assert_eq!(answer(0, 0), None);
    assert_eq!(
        answer(1, 1500),
        Some(Rejection {
            index: 0,
            retry_after: Duration::from_millis(1500)
        })
    );
    assert_eq!(
        answer(3, -1),
        Some(Rejection {
            index: 2,
            retry_after: Duration::ZERO
        })
    );
    assert_eq!(answer(-1, 5), None);
}

#[tokio::test]
async fn an_unreachable_store_refuses_a_sequence_and_a_single_consumption() {
    let store = ValkeyStore::new(ValkeySettings {
        url: "redis://127.0.0.1:1/0".to_owned(),
        connect_timeout: Duration::from_millis(200),
        command_timeout: Duration::from_millis(200),
        retry_after: Duration::from_secs(3),
        ca_pem: None,
    })
    .unwrap();
    let spec = BucketSpec {
        max_requests: 1,
        interval: Duration::from_secs(1),
    };
    let buckets = [("a".to_owned(), spec), ("b".to_owned(), spec)];

    assert!(store.consume_in_order(&buckets, UNIX_EPOCH).await.is_err());
    assert!(store.consume("a", spec, UNIX_EPOCH).await.is_err());
}

#[test]
fn the_time_is_in_seconds_since_the_epoch() {
    let later = UNIX_EPOCH.checked_add(Duration::from_millis(2500)).unwrap();
    let before = UNIX_EPOCH.checked_sub(Duration::from_secs(1)).unwrap();

    assert!((seconds(later) - 2.5).abs() < 1e-9);
    assert!(seconds(before).abs() < 1e-9);
}

#[test]
fn the_key_in_valkey_is_a_hash_that_names_no_part_of_the_key() {
    let key = storage_key("signin_email:email:ada@example.com");

    assert!(key.starts_with("rl:"));
    assert_eq!(key.len(), 3 + 43);
    assert!(!key.contains("ada"));
    assert_eq!(key, storage_key("signin_email:email:ada@example.com"));
    assert_ne!(key, storage_key("signin_email:email:bob@example.com"));
}
