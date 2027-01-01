use std::time::Duration;

use rstest::rstest;

use super::OutboxLease;

/// A lease of 30 s over publishes of at most 5 s has room for one more until 25 s have passed.
#[rstest]
#[case::whole(Duration::ZERO, true)]
#[case::the_last_moment(Duration::from_nanos(24_999_999_999), true)]
#[case::a_publish_that_ends_with_the_lease(Duration::from_secs(25), false)]
#[case::a_publish_that_outlasts_the_lease(Duration::from_nanos(25_000_000_001), false)]
#[case::spent(Duration::from_secs(30), false)]
#[case::longer_than_any_lease(Duration::MAX, false)]
fn a_publish_is_covered_only_when_it_ends_before_the_lease(
    #[case] spent: Duration,
    #[case] covered: bool,
) {
    assert_eq!(OutboxLease::DEFAULT.covers_a_publish(spent), covered);
}
