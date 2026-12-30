use std::time::Duration;

use super::{Breaker, FAILURE_THRESHOLD, OPEN_DURATION, Permit};

const START: Duration = Duration::from_secs(100);

/// A breaker that opened at [`START`].
fn opened() -> Breaker {
    let mut breaker = Breaker::default();
    for _ in 1..FAILURE_THRESHOLD {
        assert!(!breaker.record_failure(Permit::Call, START));
    }
    assert!(breaker.record_failure(Permit::Call, START));
    breaker
}

fn after(duration: Duration) -> Duration {
    START.saturating_add(duration)
}

#[test]
fn it_stays_closed_below_five_failures_in_a_row() {
    let mut breaker = Breaker::new();
    for _ in 1..FAILURE_THRESHOLD {
        breaker.record_failure(Permit::Call, START);
    }
    assert_eq!(breaker.permit(START), Permit::Call);

    assert!(!breaker.record_success(Permit::Call));

    for _ in 1..FAILURE_THRESHOLD {
        assert!(!breaker.record_failure(Permit::Call, START));
    }
    assert_eq!(breaker.permit(START), Permit::Call);
}

#[test]
fn it_skips_the_store_for_five_seconds_and_then_lets_one_probe_through() {
    let mut breaker = opened();

    assert_eq!(breaker.permit(START), Permit::Skip);
    assert_eq!(
        breaker.permit(after(Duration::from_millis(4_999))),
        Permit::Skip
    );
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Probe);
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Skip);
}

#[test]
fn a_probe_that_is_answered_closes_it_and_the_count_starts_over() {
    let mut breaker = opened();
    let now = after(OPEN_DURATION);
    assert_eq!(breaker.permit(now), Permit::Probe);

    assert!(breaker.record_success(Permit::Probe));

    assert_eq!(breaker.permit(now), Permit::Call);
    assert!(!breaker.record_failure(Permit::Call, now));
    assert_eq!(breaker.permit(now), Permit::Call);
}

#[test]
fn a_probe_that_fails_opens_it_for_another_full_duration() {
    let mut breaker = opened();
    let now = after(OPEN_DURATION);
    assert_eq!(breaker.permit(now), Permit::Probe);

    assert!(
        !breaker.record_failure(Permit::Probe, now),
        "it was open all along"
    );

    assert_eq!(
        breaker.permit(after(Duration::from_millis(9_999))),
        Permit::Skip
    );
    assert_eq!(
        breaker.permit(after(Duration::from_secs(10))),
        Permit::Probe
    );
}

#[test]
fn a_probe_that_was_lost_is_replaced_after_one_open_duration() {
    let mut breaker = opened();
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Probe);

    assert_eq!(
        breaker.permit(after(Duration::from_millis(9_999))),
        Permit::Skip
    );
    assert_eq!(
        breaker.permit(after(Duration::from_secs(10))),
        Permit::Probe
    );
}

#[test]
fn late_results_of_earlier_calls_change_nothing() {
    let mut breaker = opened();

    assert!(!breaker.record_success(Permit::Call));
    assert!(!breaker.record_failure(Permit::Call, after(Duration::from_secs(4))));

    assert_eq!(breaker.permit(after(Duration::from_secs(4))), Permit::Skip);
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Probe);
    assert!(breaker.record_success(Permit::Probe));
    assert!(!breaker.record_failure(Permit::Probe, after(OPEN_DURATION)));
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Call);
}
