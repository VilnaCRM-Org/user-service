use std::time::{Duration, SystemTime};

use rstest::rstest;

use super::until_next_day;

#[rstest]
#[case(0, 86_400)]
#[case(1, 86_399)]
#[case(86_399, 1)]
#[case(86_400 * 20_000 + 43_200, 43_200)]
fn the_wait_ends_at_midnight_utc(#[case] now: u64, #[case] wait: u64) {
    let now = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(now))
        .unwrap();

    assert_eq!(until_next_day(now), Duration::from_secs(wait));
}
