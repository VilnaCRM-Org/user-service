use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Rejection, TokenBucketStore as _};

use super::{answer, consume_chunks, seconds, storage_key};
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

fn sequence(length: usize) -> Vec<(String, BucketSpec)> {
    let spec = BucketSpec {
        max_requests: 1,
        interval: Duration::from_secs(1),
    };
    (0..length)
        .map(|number| (number.to_string(), spec))
        .collect()
}

#[tokio::test]
async fn a_long_sequence_runs_as_scripts_of_at_most_the_chunk_size_in_order() {
    let buckets = sequence(7);
    let sizes = Mutex::new(Vec::new());

    let verdict = consume_chunks(&buckets, 3, |chunk| {
        let first = chunk.first().map(|(key, _spec)| key.clone());
        sizes.lock().unwrap().push((chunk.len(), first));
        async { Ok(None) }
    })
    .await
    .unwrap();

    assert_eq!(verdict, None);
    assert_eq!(
        *sizes.lock().unwrap(),
        vec![
            (3, Some("0".to_owned())),
            (3, Some("3".to_owned())),
            (1, Some("6".to_owned()))
        ]
    );
}

#[tokio::test]
async fn a_refusal_in_a_later_chunk_keeps_its_place_in_the_sequence_and_stops_the_rest() {
    let buckets = sequence(10);
    let calls = AtomicUsize::new(0);

    let verdict = consume_chunks(&buckets, 4, |_chunk| {
        let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            Ok((call == 2).then_some(Rejection {
                index: 1,
                retry_after: Duration::from_millis(40),
            }))
        }
    })
    .await
    .unwrap();

    assert_eq!(
        verdict,
        Some(Rejection {
            index: 5,
            retry_after: Duration::from_millis(40)
        })
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the third chunk is not sent"
    );
}

#[tokio::test]
async fn a_refusal_in_the_first_chunk_sends_no_other_chunk_and_an_error_stops_too() {
    let buckets = sequence(40);
    let calls = AtomicUsize::new(0);

    let refused = consume_chunks(&buckets, 16, |_chunk| {
        calls.fetch_add(1, Ordering::SeqCst);
        async {
            Ok(Some(Rejection {
                index: 0,
                retry_after: Duration::ZERO,
            }))
        }
    })
    .await
    .unwrap();
    let failed = consume_chunks(&buckets, 16, |_chunk| {
        calls.fetch_add(1, Ordering::SeqCst);
        async {
            Err(KeyValueError::Unavailable {
                retry_after: Duration::from_secs(1),
            })
        }
    })
    .await;

    assert_eq!(refused.map(|refusal| refusal.index), Some(0));
    assert!(failed.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        consume_chunks(&[], 16, async |_chunk| Ok(None))
            .await
            .unwrap(),
        None
    );
}
