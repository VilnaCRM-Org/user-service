use std::time::{Duration, SystemTime};

use rstest::rstest;
use time::macros::date;

use super::{SignupMailLimits, SignupMailQuota, until_next_day};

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

#[test]
fn the_digest_hides_the_address_and_differs_by_day_and_key() {
    let quota = |key| SignupMailQuota::new(SignupMailLimits::default(), key);
    let day = date!(2027 - 12 - 29);
    let digest = quota("one").digest(day, "ann@example.com");

    assert_eq!(digest.len(), 32);
    assert_eq!(quota("one").digest(day, " Ann@Example.com "), digest);
    assert_ne!(quota("two").digest(day, "ann@example.com"), digest);
    assert_ne!(quota("one").digest(day, "bob@example.com"), digest);
    assert_ne!(
        quota("one").digest(date!(2027 - 12 - 30), "ann@example.com"),
        digest
    );
}

#[test]
fn the_debug_text_does_not_show_the_key() {
    let quota = SignupMailQuota::new(SignupMailLimits::default(), "top-secret");

    let text = format!("{quota:?}");

    assert!(text.contains("limits"), "{text}");
    assert!(!text.contains("116, 111, 112"), "{text}");
    assert!(!text.contains("top-secret"), "{text}");
}
