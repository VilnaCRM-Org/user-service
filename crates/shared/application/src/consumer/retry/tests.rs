use std::time::Duration;

use rstest::rstest;

use super::*;

const POLICY: RetryPolicy = RetryPolicy {
    max_attempts: 3,
    delay: Duration::from_secs(60),
};

#[rstest]
#[case::first_failure(0, Verdict::Retry { attempts: 1 })]
#[case::second_failure(1, Verdict::Retry { attempts: 2 })]
#[case::exhausted(2, Verdict::DeadLetter { attempts: 3 })]
#[case::beyond(9, Verdict::DeadLetter { attempts: 10 })]
fn a_transient_failure_is_retried_until_the_attempts_run_out(
    #[case] failed: u32,
    #[case] expected: Verdict,
) {
    let error = HandlerError::Transient("down".to_owned());

    assert_eq!(POLICY.decide(failed, &error), expected);
}

#[test]
fn a_permanent_failure_is_parked_at_once() {
    let error = HandlerError::Permanent("bad".to_owned());

    assert_eq!(
        POLICY.decide(0, &error),
        Verdict::DeadLetter { attempts: 1 }
    );
}

#[test]
fn one_attempt_means_no_retry() {
    let once = RetryPolicy {
        max_attempts: 1,
        ..POLICY
    };

    assert_eq!(
        once.decide(0, &HandlerError::Transient("x".to_owned())),
        Verdict::DeadLetter { attempts: 1 }
    );
}

#[test]
fn the_attempt_count_saturates() {
    let error = HandlerError::Transient("x".to_owned());

    assert_eq!(
        POLICY.decide(u32::MAX, &error),
        Verdict::DeadLetter { attempts: u32::MAX }
    );
}
