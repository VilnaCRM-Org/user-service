use std::time::Duration;

use shared_domain::{Classified as _, ErrorClass};

use super::{ATTEMPT_WINDOW, LOCK_DURATION, LockoutPolicy, LockoutStoreError, MAX_ATTEMPTS};

#[test]
fn the_default_policy_is_the_php_rule() {
    let policy = LockoutPolicy::default();
    assert_eq!(policy.max_attempts, 20);
    assert_eq!(policy.attempt_window, Duration::from_secs(3_600));
    assert_eq!(policy.lock_duration, Duration::from_mins(15));
    assert_eq!(MAX_ATTEMPTS, policy.max_attempts);
    assert_eq!(ATTEMPT_WINDOW, policy.attempt_window);
    assert_eq!(LOCK_DURATION, policy.lock_duration);
}

#[test]
fn an_unavailable_store_is_transient_and_names_the_retry_hint() {
    let error = LockoutStoreError {
        retry_after: Duration::from_secs(1),
    };
    assert_eq!(error.class(), ErrorClass::Transient);
    assert_eq!(
        error.to_string(),
        "the lockout store is unavailable; retry after 1s"
    );
}
