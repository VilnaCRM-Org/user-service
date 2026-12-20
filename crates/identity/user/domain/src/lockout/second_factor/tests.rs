use std::time::Duration;

use super::{MAX_FAILURES, SecondFactorPolicy, WINDOW};

#[test]
fn the_default_policy_is_ten_wrong_codes_in_fifteen_minutes() {
    let policy = SecondFactorPolicy::default();

    assert_eq!(policy.max_failures, 10);
    assert_eq!(policy.window, Duration::from_mins(15));
    assert_eq!(MAX_FAILURES, policy.max_failures);
    assert_eq!(WINDOW, policy.window);
}
