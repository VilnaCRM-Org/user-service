use shared_domain::{AuditEvent, AuditKind, AuditSubject};

use super::from_address;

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
