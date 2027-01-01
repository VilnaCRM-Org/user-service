use std::time::Duration;

use super::{Breaker, FAILURE_THRESHOLD, OPEN_DURATION, Permit};

const START: Duration = Duration::from_secs(100);

/// A breaker that opened at [`START`], and the permit of a call from before.
fn opened() -> (Breaker, Permit) {
    let mut breaker = Breaker::default();
    let call = breaker.permit(START);
    assert!(matches!(call, Permit::Call(_)));
    for _ in 1..FAILURE_THRESHOLD {
        assert!(!breaker.record_failure(call, START));
    }
    assert!(breaker.record_failure(call, START));
    (breaker, call)
}

/// The permit of the probe that `breaker` allows at `now`.
fn probe(breaker: &mut Breaker, now: Duration) -> Permit {
    let permit = breaker.permit(now);
    assert!(matches!(permit, Permit::Probe(_)), "{permit:?}");
    permit
}

fn after(duration: Duration) -> Duration {
    START.saturating_add(duration)
}

#[test]
fn it_stays_closed_below_five_failures_in_a_row() {
    let mut breaker = Breaker::new();
    let call = breaker.permit(START);
    for _ in 1..FAILURE_THRESHOLD {
        breaker.record_failure(call, START);
    }
    assert_eq!(breaker.permit(START), call);

    assert!(!breaker.record_success(call));

    for _ in 1..FAILURE_THRESHOLD {
        assert!(!breaker.record_failure(call, START));
    }
    assert_eq!(breaker.permit(START), call);
}

#[test]
fn it_skips_the_store_for_five_seconds_and_then_lets_one_probe_through() {
    let (mut breaker, _call) = opened();

    assert_eq!(breaker.permit(START), Permit::Skip);
    assert_eq!(
        breaker.permit(after(Duration::from_millis(4_999))),
        Permit::Skip
    );
    probe(&mut breaker, after(OPEN_DURATION));
    assert_eq!(breaker.permit(after(OPEN_DURATION)), Permit::Skip);
}

#[test]
fn a_probe_that_is_answered_closes_it_and_the_count_starts_over() {
    let (mut breaker, _call) = opened();
    let now = after(OPEN_DURATION);
    let probe = probe(&mut breaker, now);

    assert!(breaker.record_success(probe));

    let call = breaker.permit(now);
    assert!(matches!(call, Permit::Call(_)));
    assert!(!breaker.record_failure(call, now));
    assert_eq!(breaker.permit(now), call);
}

#[test]
fn a_probe_that_fails_opens_it_for_another_full_duration() {
    let (mut breaker, _call) = opened();
    let now = after(OPEN_DURATION);
    let failed = probe(&mut breaker, now);

    assert!(
        !breaker.record_failure(failed, now),
        "it was open all along"
    );

    assert_eq!(
        breaker.permit(after(Duration::from_millis(9_999))),
        Permit::Skip
    );
    probe(&mut breaker, after(Duration::from_secs(10)));
}

#[test]
fn the_duration_starts_when_the_probe_fails_and_not_when_it_was_sent() {
    let (mut breaker, _call) = opened();
    let slow = probe(&mut breaker, after(Duration::from_secs(5)));

    assert!(!breaker.record_failure(slow, after(Duration::from_secs(7))));

    assert_eq!(
        breaker.permit(after(Duration::from_millis(11_999))),
        Permit::Skip
    );
    probe(&mut breaker, after(Duration::from_secs(12)));
}

#[test]
fn a_probe_that_was_lost_is_replaced_and_its_late_result_changes_nothing() {
    let (mut breaker, _call) = opened();
    let lost = probe(&mut breaker, after(OPEN_DURATION));
    assert_eq!(
        breaker.permit(after(Duration::from_millis(9_999))),
        Permit::Skip
    );
    let now = after(Duration::from_secs(10));
    let next = probe(&mut breaker, now);
    breaker.record_failure(next, now);

    assert!(!breaker.record_success(lost));
    assert!(!breaker.record_failure(lost, after(Duration::from_secs(14))));

    assert_eq!(breaker.permit(after(Duration::from_secs(14))), Permit::Skip);
    probe(&mut breaker, after(Duration::from_secs(15)));
}

#[test]
fn late_results_of_earlier_calls_change_nothing() {
    let (mut breaker, before) = opened();

    assert!(!breaker.record_success(before));
    assert!(!breaker.record_failure(before, after(Duration::from_secs(4))));

    assert_eq!(breaker.permit(after(Duration::from_secs(4))), Permit::Skip);
    let probe = probe(&mut breaker, after(OPEN_DURATION));
    assert!(breaker.record_success(probe));
    for _ in 0..FAILURE_THRESHOLD {
        assert!(!breaker.record_failure(before, after(OPEN_DURATION)));
        assert!(!breaker.record_failure(probe, after(OPEN_DURATION)));
    }
    assert!(matches!(
        breaker.permit(after(OPEN_DURATION)),
        Permit::Call(_)
    ));
}
