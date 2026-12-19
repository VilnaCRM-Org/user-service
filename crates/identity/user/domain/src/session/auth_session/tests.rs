use std::time::{Duration, SystemTime};

use super::{ClientContext, RevocationReason, Session};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn session() -> Session {
    Session::open(
        "s1".to_owned(),
        "u1".to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent".to_owned(),
        },
        (at(10), at(100)),
        true,
    )
}

#[test]
fn a_new_session_is_open_and_keeps_what_it_was_given() {
    let session = session();

    assert_eq!(session.id, "s1");
    assert_eq!(session.user_id, "u1");
    assert_eq!(session.ip_address, "203.0.113.9");
    assert_eq!(session.user_agent, "agent");
    assert_eq!(session.created_at, at(10));
    assert!(session.remember_me);
    assert!(!session.is_revoked());
    assert_eq!(session.revoked_reason, None);
}

#[test]
fn a_session_expires_after_its_last_second_and_not_at_it() {
    let session = session();

    assert!(!session.is_expired(at(100)));
    assert!(session.is_expired(at(101)));
    assert!(session.is_active(at(100)));
    assert!(!session.is_active(at(101)));
}

#[test]
fn a_revoked_session_is_not_active_and_keeps_its_first_reason() {
    let mut session = session();

    session.revoke(at(20), RevocationReason::PasswordReset);
    session.revoke(at(30), RevocationReason::EmailChange);

    assert!(session.is_revoked());
    assert!(!session.is_active(at(20)));
    assert_eq!(session.revoked_at, Some(at(20)));
    assert_eq!(
        session.revoked_reason,
        Some(RevocationReason::PasswordReset)
    );
}
