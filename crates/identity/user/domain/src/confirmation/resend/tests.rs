use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::Uuid;

use super::ResendTooSoon;
use crate::confirmation::{ConfirmationToken, LIFETIME};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn user() -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(7))
}

fn token(times_sent: u32, allowed: u64, expires: u64) -> ConfirmationToken {
    ConfirmationToken {
        token_hash: "a".repeat(64),
        user_id: user(),
        email: "a@b.co".to_owned(),
        times_sent,
        allowed_to_send_after: at(allowed),
        expires_at: at(expires),
    }
}

fn resend(
    previous: Option<&ConfirmationToken>,
    now: u64,
) -> Result<ConfirmationToken, ResendTooSoon> {
    ConfirmationToken::resend(
        previous,
        "b".repeat(64),
        user(),
        "a@b.co".to_owned(),
        at(now),
    )
}

#[test]
fn the_refusal_has_its_code_and_template() {
    assert_eq!(ResendTooSoon::CODE, "CONFIRMATION_RESEND_TOO_SOON");
    assert_eq!(ResendTooSoon::TRANSLATION_TEMPLATE, "error.user-timed-out");
}

#[test]
fn a_user_without_a_token_gets_a_first_one() {
    let next = resend(None, 1_000).unwrap();
    assert_eq!(next.token_hash, "b".repeat(64));
    assert_eq!(next.times_sent, 1);
    assert_eq!(next.allowed_to_send_after, at(1_060));
    assert_eq!(next.expires_at, at(1_000).checked_add(LIFETIME).unwrap());
}

#[test]
fn an_expired_token_counts_as_none() {
    let previous = token(4, 5_000, 1_000);
    let next = resend(Some(&previous), 1_000).unwrap();
    assert_eq!(next.times_sent, 1);
    assert_eq!(next.allowed_to_send_after, at(1_060));
}

#[rstest]
#[case(900)]
#[case(1_000)]
fn a_resend_before_or_at_the_end_of_the_wait_is_refused_with_the_moment(#[case] now: u64) {
    let previous = token(1, 1_000, 90_000);
    let refused = resend(Some(&previous), now).unwrap_err();
    assert_eq!(
        refused,
        ResendTooSoon {
            retry_at: at(1_000)
        }
    );
}

#[rstest]
#[case(1, 1_001, 2, 1_061)]
#[case(2, 1_001, 3, 1_181)]
#[case(3, 1_001, 4, 1_241)]
#[case(4, 1_001, 5, 87_401)]
#[case(5, 1_001, 6, 1_001)]
#[case(9, 1_001, 10, 1_001)]
fn a_resend_after_the_wait_walks_the_backoff(
    #[case] sent: u32,
    #[case] now: u64,
    #[case] expected_sent: u32,
    #[case] due: u64,
) {
    let previous = token(sent, 1_000, 90_000);
    let next = resend(Some(&previous), now).unwrap();
    assert_eq!(next.times_sent, expected_sent);
    assert_eq!(next.allowed_to_send_after, at(due));
    assert_eq!(next.expires_at, at(now).checked_add(LIFETIME).unwrap());
    assert_eq!(next.token_hash, "b".repeat(64));
}

#[test]
fn a_token_confirms_its_address_until_it_expires() {
    let token = token(1, 1_000, 2_000);
    assert!(token.confirms("a@b.co", at(1_999)));
    assert!(!token.confirms("a@b.co", at(2_000)));
    assert!(!token.confirms("other@b.co", at(1_000)));
}
