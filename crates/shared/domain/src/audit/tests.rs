use std::net::{IpAddr, Ipv4Addr};

use rstest::rstest;

use super::{AuditEvent, AuditKind, AuditLog as _, AuditSubject, NoAudit};
use crate::value_object::uuid::Uuid;

#[rstest]
#[case(AuditKind::SigninSuccess, "auth.signin.success")]
#[case(AuditKind::SigninFailure, "auth.signin.failure")]
#[case(AuditKind::Lockout, "auth.lockout")]
#[case(AuditKind::TokenRefresh, "auth.token.refresh")]
#[case(AuditKind::TokenRefreshReuse, "auth.token.refresh.reuse")]
#[case(AuditKind::TwoFactorSuccess, "auth.2fa.success")]
#[case(AuditKind::TwoFactorFailure, "auth.2fa.failure")]
#[case(AuditKind::RecoveryCodeUsed, "auth.recovery_code.used")]
#[case(AuditKind::PasswordResetRequested, "auth.password_reset.requested")]
#[case(AuditKind::PasswordResetCompleted, "auth.password_reset.completed")]
#[case(AuditKind::SessionRevoked, "auth.session.revoked")]
#[case(AuditKind::PasskeyRegistered, "auth.passkey.registered")]
#[case(AuditKind::PasskeyRemoved, "auth.passkey.removed")]
#[case(AuditKind::AccountChangeRefused, "auth.account.change_refused")]
fn names_the_event(#[case] kind: AuditKind, #[case] name: &str) {
    assert_eq!(kind.name(), name);
}

#[test]
fn builds_an_event_step_by_step() {
    let session = Uuid::parse("8be90127-9840-4235-a6da-39b8debfb290").unwrap();
    let address = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));

    let event = AuditEvent::new(AuditKind::SigninFailure, AuditSubject::Anonymous)
        .with_session(session)
        .with_client_ip(address)
        .with_reason("invalid_credentials");

    assert_eq!(event.session_id, Some(session));
    assert_eq!(event.client_ip, Some(address));
    assert_eq!(event.reason, Some("invalid_credentials"));
    assert_eq!(event.subject, AuditSubject::Anonymous);
}

#[test]
fn a_new_event_has_no_optional_field() {
    let event = AuditEvent::new(AuditKind::Lockout, AuditSubject::Anonymous);

    assert_eq!(
        (event.session_id, event.client_ip, event.reason),
        (None, None, None)
    );
}

#[test]
fn the_null_channel_accepts_everything() {
    NoAudit.record(&AuditEvent::new(
        AuditKind::Lockout,
        AuditSubject::Anonymous,
    ));
}
