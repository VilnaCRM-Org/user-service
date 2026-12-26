use shared_domain::{AuditEvent, AuditKind, AuditSubject};

use super::{from_address, refused_change};
use crate::command::sign_in::doubles::RecordedAudit;

fn event() -> AuditEvent {
    AuditEvent::new(AuditKind::SigninFailure, AuditSubject::Anonymous)
}

#[test]
fn an_ipv4_address_is_kept() {
    let found = from_address(event(), "203.0.113.7");

    assert_eq!(found.client_ip, Some("203.0.113.7".parse().unwrap()));
}

#[test]
fn an_ipv6_address_is_kept() {
    let found = from_address(event(), "2001:db8::1");

    assert_eq!(found.client_ip, Some("2001:db8::1".parse().unwrap()));
}

#[test]
fn text_that_is_not_an_address_is_dropped() {
    for text in ["", "unknown", "alice@example.com", "203.0.113.7:80"] {
        assert_eq!(from_address(event(), text), event(), "{text:?}");
    }
}

#[test]
fn a_failure_of_another_kind_writes_no_line() {
    let audit = RecordedAudit::default();

    refused_change(&audit, Some("not-an-id"), None, "203.0.113.7", None);

    assert_eq!(audit.events(), []);
}

#[test]
fn a_caller_that_is_not_a_user_is_anonymous() {
    let audit = RecordedAudit::default();

    refused_change(
        &audit,
        Some("not-an-id"),
        Some("nor-this"),
        "203.0.113.7",
        Some("forbidden"),
    );

    let events = audit.events();
    assert_eq!(events[0].subject, AuditSubject::Anonymous);
    assert_eq!(events[0].session_id, None);
    assert_eq!(events[0].client_ip, Some("203.0.113.7".parse().unwrap()));
}
