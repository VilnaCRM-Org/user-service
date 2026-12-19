use std::net::{IpAddr, Ipv4Addr};

use shared_domain::{AuditEvent, AuditKind, AuditLog as _, AuditSubject, NormalizedEmail, Uuid};

use super::{AUDIT_TARGET, TracingAuditLog};
use crate::telemetry::log::tests::capture;

const SALT: &str = "pepper";
const USER: &str = "8be90127-9840-4235-a6da-39b8debfb290";
const SESSION: &str = "11111111-2222-4333-8444-555555555555";

fn email() -> NormalizedEmail {
    NormalizedEmail::parse("Someone@Example.com").unwrap()
}

#[test]
fn the_account_hash_is_the_salted_sha256_of_the_normalised_email() {
    let log = TracingAuditLog::new(SALT);

    // echo -n 'pepper:someone@example.com' | sha256sum
    assert_eq!(
        log.account_hash(&email()),
        "7d7c96c4e48a3f8adcb1befa7aa82ec9490921bd43e25f23fce51a4530357d63"
    );
    assert_ne!(
        log.account_hash(&email()),
        TracingAuditLog::new("other").account_hash(&email())
    );
}

#[test]
fn writes_a_known_user_event_on_the_audit_channel() {
    let log = TracingAuditLog::new(SALT);
    let event = AuditEvent::new(
        AuditKind::SigninSuccess,
        AuditSubject::User(Uuid::parse(USER).unwrap()),
    )
    .with_session(Uuid::parse(SESSION).unwrap())
    .with_client_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)));

    let lines = capture(|| log.record(&event));

    assert_eq!(lines.len(), 1);
    let line = lines[0].as_object().unwrap();
    assert_eq!(line["target"], AUDIT_TARGET);
    assert_eq!(line["channel"], "auth_audit");
    assert_eq!(line["event"], "auth.signin.success");
    assert_eq!(line["user_id"], USER);
    assert_eq!(line["session_id"], SESSION);
    assert_eq!(line["client_ip"], "192.0.2.7");
    assert!(!line.contains_key("account_ref"));
    assert!(!line.contains_key("reason"));
}

#[test]
fn identifies_an_unknown_account_by_the_hash_and_never_by_the_address() {
    let log = TracingAuditLog::new(SALT);
    let event = AuditEvent::new(
        AuditKind::SigninFailure,
        AuditSubject::UnknownAccount(email()),
    )
    .with_reason("invalid_credentials");

    let lines = capture(|| log.record(&event));

    let line = lines[0].as_object().unwrap();
    assert_eq!(line["account_ref"], log.account_hash(&email()));
    assert_eq!(line["reason"], "invalid_credentials");
    assert!(!line.contains_key("user_id"));
    assert!(!lines[0].to_string().to_lowercase().contains("someone"));
}

#[test]
fn an_anonymous_event_names_nobody() {
    let log = TracingAuditLog::new(SALT);

    let lines = capture(|| {
        log.record(&AuditEvent::new(
            AuditKind::Lockout,
            AuditSubject::Anonymous,
        ));
    });

    let line = lines[0].as_object().unwrap();
    assert_eq!(line["event"], "auth.lockout");
    assert!(!line.contains_key("user_id") && !line.contains_key("account_ref"));
}

#[test]
fn writes_the_replay_of_a_refresh_token_at_the_highest_level() {
    let log = TracingAuditLog::new(SALT);
    let theft = AuditEvent::new(
        AuditKind::TokenRefreshReuse,
        AuditSubject::User(Uuid::parse(USER).unwrap()),
    )
    .with_reason("grace_period_expired");
    let refresh = AuditEvent::new(
        AuditKind::TokenRefresh,
        AuditSubject::User(Uuid::parse(USER).unwrap()),
    );

    let lines = capture(|| {
        log.record(&theft);
        log.record(&refresh);
    });

    assert_eq!(lines[0]["level"], "ERROR");
    assert_eq!(lines[0]["event"], "auth.token.refresh.reuse");
    assert_eq!(lines[0]["reason"], "grace_period_expired");
    assert_eq!(lines[1]["level"], "INFO");
}
