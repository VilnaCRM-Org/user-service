use std::sync::atomic::Ordering;
use std::time::Duration;

use time::OffsetDateTime;

use super::{LEASE_SWEEP_INTERVAL, SweepThrottle};

fn at(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap()
}

#[test]
fn the_interval_of_the_sweep_is_ten_seconds() {
    assert_eq!(LEASE_SWEEP_INTERVAL, Duration::from_secs(10));
}

#[test]
fn the_first_claim_sweeps() {
    assert!(SweepThrottle::new(LEASE_SWEEP_INTERVAL).due(at(1_000)));
}

#[test]
fn a_claim_within_the_interval_does_not_sweep_and_one_after_it_does() {
    let throttle = SweepThrottle::new(LEASE_SWEEP_INTERVAL);

    assert!(throttle.due(at(1_000)));
    assert!(!throttle.due(at(1_000)));
    assert!(!throttle.due(at(1_009)));
    assert!(throttle.due(at(1_010)));
    assert!(!throttle.due(at(1_015)));
}

#[test]
fn a_clock_that_went_back_sweeps_again() {
    let throttle = SweepThrottle::new(LEASE_SWEEP_INTERVAL);
    assert!(throttle.due(at(1_000)));

    assert!(throttle.due(at(500)));
}

#[test]
fn a_failed_sweep_is_tried_again_by_the_next_claim() {
    let throttle = SweepThrottle::new(LEASE_SWEEP_INTERVAL);
    let before = throttle.last.load(Ordering::SeqCst);
    assert!(throttle.due(at(1_000)));

    throttle.failed(before);

    assert!(throttle.due(at(1_001)));
}

#[test]
fn an_interval_too_long_for_a_counter_is_capped() {
    let throttle = SweepThrottle::new(Duration::MAX);

    assert!(throttle.due(at(1_000)));
    assert!(!throttle.due(at(2_000)));
}
