use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::rate_limit::{BucketSpec, Consumption, TokenBucketStore as _};

use super::InMemoryBuckets;

const SPEC: BucketSpec = BucketSpec {
    max_requests: 2,
    interval: Duration::from_secs(60),
};

#[tokio::test]
async fn each_key_has_its_own_bucket_and_time_refills_it() {
    let store = InMemoryBuckets::new();
    let start = UNIX_EPOCH + Duration::from_secs(1_000);

    assert_eq!(
        store.consume("a", SPEC, start).await,
        Ok(Consumption::Accepted)
    );
    assert_eq!(
        store.consume("a", SPEC, start).await,
        Ok(Consumption::Accepted)
    );
    assert!(matches!(
        store.consume("a", SPEC, start).await,
        Ok(Consumption::Rejected { .. })
    ));
    assert_eq!(
        store.consume("b", SPEC, start).await,
        Ok(Consumption::Accepted)
    );
    assert_eq!(
        store
            .consume("a", SPEC, start + Duration::from_secs(30))
            .await,
        Ok(Consumption::Accepted)
    );
}
