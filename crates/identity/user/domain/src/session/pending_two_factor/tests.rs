use std::time::{Duration, SystemTime};

use super::{MAX_FAILED_ATTEMPTS, PENDING_TWO_FACTOR_TTL, PendingTwoFactor};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn pending() -> PendingTwoFactor {
    PendingTwoFactor::begin("p1".to_owned(), "u1".to_owned(), at(1_000))
}

#[test]
fn a_step_lasts_five_minutes_and_starts_clean() {
    let step = pending();

    assert_eq!(PENDING_TWO_FACTOR_TTL, Duration::from_secs(300));
    assert_eq!(step.expires_at, at(1_300));
    assert!(!step.remember_me);
    assert_eq!(step.failed_attempts, 0);
}

#[test]
fn a_step_that_would_end_after_the_end_of_time_ends_when_it_begins() {
    let last = SystemTime::UNIX_EPOCH
        .checked_add(Duration::new(u64::try_from(i64::MAX).unwrap(), 0))
        .unwrap();

    let step = PendingTwoFactor::begin("p".to_owned(), "u".to_owned(), last);

    assert_eq!(step.expires_at, last);
}

#[test]
fn remember_me_is_kept_on_a_copy() {
    assert!(pending().with_remember_me().remember_me);
}

#[test]
fn a_step_expires_after_its_last_second_and_not_at_it() {
    let step = pending();

    assert!(!step.is_expired(at(1_300)));
    assert!(step.is_expired(at(1_301)));
}

#[test]
fn the_fifth_wrong_code_exhausts_the_attempts() {
    let mut step = pending();

    for _ in 1..MAX_FAILED_ATTEMPTS {
        step.record_failed_attempt();
        assert!(!step.has_exhausted_attempts());
    }
    step.record_failed_attempt();

    assert!(step.has_exhausted_attempts());
    assert_eq!(step.failed_attempts, 5);
}

#[test]
fn the_counter_stops_at_its_maximum() {
    let mut step = PendingTwoFactor {
        failed_attempts: u32::MAX,
        ..pending()
    };

    step.record_failed_attempt();

    assert_eq!(step.failed_attempts, u32::MAX);
}
