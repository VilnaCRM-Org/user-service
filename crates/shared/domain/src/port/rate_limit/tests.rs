use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::{BucketSpec, Consumption, Rejection, TokenBucketStore};
use crate::port::kv::KeyValueError;

const SPEC: BucketSpec = BucketSpec {
    max_requests: 1,
    interval: Duration::from_secs(1),
};

/// Refuses the keys it was told to and records what it was asked for: key, spec and time.
#[derive(Debug, Default)]
struct Scripted {
    empty: Vec<&'static str>,
    down: bool,
    asked: Mutex<Vec<(String, BucketSpec, SystemTime)>>,
}

#[async_trait::async_trait]
impl TokenBucketStore for Scripted {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.asked.lock().unwrap().push((key.to_owned(), spec, now));
        if self.down {
            return Err(KeyValueError::Unavailable {
                retry_after: Duration::from_secs(4),
            });
        }
        Ok(if self.empty.contains(&key) {
            Consumption::Rejected {
                retry_after: Duration::from_secs(2),
            }
        } else {
            Consumption::Accepted
        })
    }
}

fn keys_asked(store: &Scripted) -> Vec<String> {
    store
        .asked
        .lock()
        .unwrap()
        .iter()
        .map(|(key, _spec, _now)| key.clone())
        .collect()
}

fn buckets(keys: &[&str]) -> Vec<(String, BucketSpec)> {
    keys.iter().map(|key| ((*key).to_owned(), SPEC)).collect()
}

#[tokio::test]
async fn a_sequence_of_full_buckets_is_accepted_in_order() {
    let store = Scripted::default();

    let answer = store
        .consume_in_order(&buckets(&["a", "b"]), SystemTime::UNIX_EPOCH)
        .await;

    assert_eq!(answer, Ok(None));
    assert_eq!(keys_asked(&store), ["a", "b"]);
}

#[tokio::test]
async fn each_bucket_is_asked_with_its_own_spec_and_the_time_of_the_sequence() {
    let store = Scripted::default();
    let specs = [
        BucketSpec {
            max_requests: 1,
            interval: Duration::from_secs(1),
        },
        BucketSpec {
            max_requests: 7,
            interval: Duration::from_secs(60),
        },
        BucketSpec {
            max_requests: 30,
            interval: Duration::from_hours(1),
        },
    ];
    let buckets: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .zip(specs)
        .map(|(key, spec)| (key.to_owned(), spec))
        .collect();
    let now = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_234))
        .unwrap();

    store.consume_in_order(&buckets, now).await.unwrap();

    assert_eq!(
        *store.asked.lock().unwrap(),
        [
            ("a".to_owned(), specs[0], now),
            ("b".to_owned(), specs[1], now),
            ("c".to_owned(), specs[2], now)
        ]
    );
}

#[tokio::test]
async fn a_sequence_stops_at_the_first_empty_bucket() {
    let store = Scripted {
        empty: vec!["b"],
        ..Scripted::default()
    };

    let answer = store
        .consume_in_order(&buckets(&["a", "b", "c"]), SystemTime::UNIX_EPOCH)
        .await;

    assert_eq!(
        answer,
        Ok(Some(Rejection {
            index: 1,
            retry_after: Duration::from_secs(2)
        }))
    );
    assert_eq!(keys_asked(&store), ["a", "b"]);
}

#[tokio::test]
async fn a_store_that_fails_fails_the_sequence() {
    let store = Scripted {
        down: true,
        ..Scripted::default()
    };

    let answer = store
        .consume_in_order(&buckets(&["a"]), SystemTime::UNIX_EPOCH)
        .await;

    assert_eq!(
        answer,
        Err(KeyValueError::Unavailable {
            retry_after: Duration::from_secs(4)
        })
    );
}
