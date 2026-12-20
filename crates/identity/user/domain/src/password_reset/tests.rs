use std::time::{Duration, SystemTime};

use shared_domain::Uuid;
use shared_domain::port::outbox::OutboxMessage;

use super::{Admission, PasswordResetIssue, PasswordResetToken};

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000_000))
        .unwrap()
}

fn user() -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(7))
}

fn token() -> PasswordResetToken {
    PasswordResetToken::issue("a".repeat(64), user(), now(), Duration::from_hours(1))
}

#[test]
fn an_issued_token_is_unused_and_valid_for_its_lifetime() {
    let token = token();

    assert_eq!(token.token_hash, "a".repeat(64));
    assert_eq!(token.user_id, user());
    assert_eq!(token.created_at, now());
    assert_eq!(token.expires_at, now() + Duration::from_hours(1));
    assert!(!token.is_used);
}

#[test]
fn a_token_is_valid_until_the_instant_it_expires_and_expired_after_it() {
    let token = token();

    assert!(!token.is_expired(now()));
    assert!(!token.is_expired(token.expires_at));
    assert!(token.is_expired(token.expires_at + Duration::from_nanos(1)));
}

#[test]
fn a_lifetime_beyond_the_calendar_leaves_the_token_expiring_at_its_issue() {
    let token = PasswordResetToken::issue("b".repeat(64), user(), now(), Duration::MAX);

    assert_eq!(token.expires_at, now());
}

#[test]
fn marking_a_token_used_is_remembered() {
    let mut token = token();

    token.mark_used();

    assert!(token.is_used);
}

#[test]
fn the_debug_form_of_an_issue_names_the_user_and_hides_the_rest() {
    let issue = PasswordResetIssue {
        email: "owner@example.com".to_owned(),
        token: token(),
        outbox: vec![OutboxMessage {
            id: user(),
            topic: "t".to_owned(),
            key: "k".to_owned(),
            event_type: "e".to_owned(),
            payload: "secret-payload".to_owned(),
            occurred_at: now(),
        }],
        mails: Vec::new(),
    };

    let text = format!("{issue:?}");

    assert!(text.contains("PasswordResetIssue"));
    assert!(text.contains("user_id"));
    assert!(!text.contains("secret-payload"));
    assert!(!text.contains(&"a".repeat(64)));
}

#[test]
fn the_admissions_differ() {
    assert_ne!(Admission::Allowed, Admission::Limited);
}
