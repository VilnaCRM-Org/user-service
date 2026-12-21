use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::port::kv::KeyValueError;
use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore};
use test_support::clock::FakeClock;
use user_domain::password_reset::{Admission, LimiterUnavailable, PasswordResetLimiter as _};

use super::{BucketPasswordResetLimiter, UnlimitedPasswordResets};

const SPEC: BucketSpec = BucketSpec {
    max_requests: 3,
    interval: Duration::from_hours(1),
};

#[derive(Debug)]
struct Store {
    answer: Result<Consumption, KeyValueError>,
    asked: Mutex<Vec<(String, BucketSpec, SystemTime)>>,
}

impl Store {
    fn answering(answer: Result<Consumption, KeyValueError>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: Mutex::default(),
        })
    }
}

#[async_trait]
impl TokenBucketStore for Store {
    async fn consume(
        &self,
        key: &str,
        spec: BucketSpec,
        now: SystemTime,
    ) -> Result<Consumption, KeyValueError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((key.to_owned(), spec, now));
        self.answer
    }
}

fn limiter(store: &Arc<Store>) -> BucketPasswordResetLimiter {
    BucketPasswordResetLimiter::new(
        Arc::<Store>::clone(store),
        SPEC,
        Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
    )
}

#[tokio::test]
async fn a_token_in_the_bucket_admits_the_request_with_the_key_of_the_address() {
    let store = Store::answering(Ok(Consumption::Accepted));

    let admission = limiter(&store).admit("a@b.co").await;

    assert_eq!(admission, Ok(Admission::Allowed));
    let asked = store.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        vec![(
            "password_reset:email:a@b.co".to_owned(),
            SPEC,
            SystemTime::UNIX_EPOCH
        )]
    );
}

#[tokio::test]
async fn an_empty_bucket_limits_the_request() {
    let store = Store::answering(Ok(Consumption::Rejected {
        retry_after: Duration::from_mins(20),
    }));

    assert_eq!(
        limiter(&store).admit("a@b.co").await,
        Ok(Admission::Limited)
    );
}

#[tokio::test]
async fn an_unreachable_bucket_store_is_an_unavailable_limiter() {
    let store = Store::answering(Err(KeyValueError::Unavailable {
        retry_after: Duration::from_secs(1),
    }));

    assert_eq!(
        limiter(&store).admit("a@b.co").await,
        Err(LimiterUnavailable)
    );
}

#[tokio::test]
async fn without_buckets_every_request_passes() {
    assert_eq!(
        UnlimitedPasswordResets.admit("a@b.co").await,
        Ok(Admission::Allowed)
    );
}
