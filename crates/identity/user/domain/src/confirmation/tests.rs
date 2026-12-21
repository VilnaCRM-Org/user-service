use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::Uuid;

use super::{ConfirmationToken, LIFETIME, RESEND_BACKOFF_MINUTES, TOKEN_BYTES, backoff};

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000_000))
        .unwrap()
}

fn user() -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(7))
}

#[test]
fn a_token_is_thirty_two_bytes_valid_for_a_day() {
    assert_eq!(TOKEN_BYTES, 32);
    assert_eq!(LIFETIME, Duration::from_hours(24));
}

#[test]
fn an_issued_token_counts_its_first_mail_and_waits_one_minute() {
    let token = ConfirmationToken::issue("a".repeat(64), user(), "a@b.co".to_owned(), now());
    assert_eq!(token.times_sent, 1);
    assert_eq!(token.token_hash, "a".repeat(64));
    assert_eq!(token.user_id, user());
    assert_eq!(token.email, "a@b.co");
    assert_eq!(
        token.allowed_to_send_after,
        now().checked_add(Duration::from_secs(60)).unwrap()
    );
    assert_eq!(token.expires_at, now().checked_add(LIFETIME).unwrap());
}

#[rstest]
#[case(0, 1)]
#[case(1, 1)]
#[case(2, 3)]
#[case(3, 4)]
#[case(4, 1440)]
#[case(5, 0)]
#[case(6, 0)]
#[case(1000, 0)]
fn the_backoff_follows_the_php_table(#[case] index: usize, #[case] minutes: u64) {
    assert_eq!(backoff(index), Duration::from_mins(minutes));
}

#[test]
fn the_table_has_six_steps() {
    assert_eq!(RESEND_BACKOFF_MINUTES, [1, 1, 3, 4, 1440, 0]);
}

#[test]
fn a_time_at_the_end_of_the_calendar_stays_as_it_is() {
    let end = SystemTime::UNIX_EPOCH
        .checked_add(Duration::MAX)
        .unwrap_or_else(now);
    let token = ConfirmationToken::issue("a".repeat(64), user(), "a@b.co".to_owned(), end);
    assert!(token.expires_at >= end);
}
