use std::time::{Duration, UNIX_EPOCH};

use rstest::rstest;
use shared_domain::port::rate_limit::{BucketSpec, Consumption};

use super::{Bucket, consume, seconds};

const SPEC: BucketSpec = BucketSpec {
    max_requests: 5,
    interval: Duration::from_secs(10),
};

fn drain(spec: BucketSpec, now: f64) -> Bucket {
    let mut bucket = None;
    for _ in 0..spec.max_requests {
        let (next, answer) = consume(bucket, spec, now);
        assert_eq!(answer, Consumption::Accepted);
        bucket = Some(next);
    }
    bucket.unwrap()
}

#[test]
fn a_new_bucket_starts_full_and_takes_one_token() {
    let (bucket, answer) = consume(None, SPEC, 100.0);

    assert_eq!(answer, Consumption::Accepted);
    assert_eq!(
        bucket,
        Bucket {
            tokens: 4.0,
            updated: 100.0
        }
    );
}

#[test]
fn the_request_after_the_last_token_is_refused_with_the_time_to_the_next_token() {
    let empty = drain(SPEC, 100.0);

    let (after, answer) = consume(Some(empty), SPEC, 100.0);

    assert_eq!(
        answer,
        Consumption::Rejected {
            retry_after: Duration::from_secs(2)
        }
    );
    assert_eq!(after, empty);
}

#[test]
fn the_bucket_refills_continuously() {
    let empty = drain(SPEC, 100.0);

    let (_, early) = consume(Some(empty), SPEC, 101.9);
    let (bucket, on_time) = consume(Some(empty), SPEC, 102.0);

    assert!(matches!(early, Consumption::Rejected { .. }));
    assert_eq!(on_time, Consumption::Accepted);
    assert!(bucket.tokens.abs() < 1e-9);
}

#[test]
fn a_partial_token_shortens_the_wait() {
    let empty = drain(SPEC, 100.0);

    let (_, answer) = consume(Some(empty), SPEC, 101.5);

    assert_eq!(
        answer,
        Consumption::Rejected {
            retry_after: Duration::from_millis(500)
        }
    );
}

#[test]
fn the_bucket_never_holds_more_than_its_capacity() {
    let empty = drain(SPEC, 100.0);

    let (bucket, answer) = consume(Some(empty), SPEC, 10_000.0);

    assert_eq!(answer, Consumption::Accepted);
    assert_eq!(bucket.tokens, 4.0);
}

#[test]
fn a_clock_that_went_back_neither_refills_nor_moves_the_stored_time_back() {
    let empty = drain(SPEC, 100.0);

    let (bucket, answer) = consume(Some(empty), SPEC, 50.0);

    assert!(matches!(answer, Consumption::Rejected { .. }));
    assert_eq!(bucket.updated, 100.0);
}

#[rstest]
#[case(1, 60, 60_000)]
#[case(3, 1, 334)]
#[case(1000, 1, 1)]
fn the_wait_is_rounded_up_to_a_millisecond(
    #[case] max_requests: u32,
    #[case] interval_secs: u64,
    #[case] expected_millis: u64,
) {
    let spec = BucketSpec {
        max_requests,
        interval: Duration::from_secs(interval_secs),
    };
    let empty = drain(spec, 100.0);

    let (_, answer) = consume(Some(empty), spec, 100.0);

    assert_eq!(
        answer,
        Consumption::Rejected {
            retry_after: Duration::from_millis(expected_millis)
        }
    );
}

#[test]
fn the_time_is_in_seconds_since_the_epoch() {
    assert_eq!(seconds(UNIX_EPOCH + Duration::from_millis(1500)), 1.5);
    assert_eq!(seconds(UNIX_EPOCH - Duration::from_secs(1)), 0.0);
}
