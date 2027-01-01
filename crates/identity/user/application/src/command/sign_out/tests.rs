use crate::audit::doubles::assert_refused;
use serde_json::{Value, json};
use shared_domain::{AuditKind, AuditSubject, Uuid};
use user_domain::access_token::Principal;
use user_domain::session::RevocationReason;

use super::doubles::{Call, FakeSignOut, Rig, SESSION_ID, caller};
use super::{SignOutFailure, audit_event};
use crate::command::sign_in::doubles::USER_ID;
use crate::command::two_factor::doubles::FoundSession;

const CLIENT: &str = "203.0.113.7";

fn payload(rig: &Rig) -> Value {
    let Some(Call::One { outbox, .. }) = rig.calls().into_iter().next() else {
        panic!("the store was not asked to sign out");
    };
    serde_json::from_str(&outbox[0].payload).unwrap()
}

#[tokio::test]
async fn the_session_of_the_token_is_signed_out_with_its_event() {
    let rig = Rig::default();

    rig.sign_out.sign_out(&caller(), CLIENT).await.unwrap();

    let Some(Call::One {
        session_id, outbox, ..
    }) = rig.calls().into_iter().next()
    else {
        panic!("the store was not asked to sign out");
    };
    assert_eq!(session_id, SESSION_ID);
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].topic, "user.events.v1");
    assert_eq!(outbox[0].key, USER_ID);
    assert_eq!(outbox[0].event_type, "user.session.revoked");
}

#[tokio::test]
async fn the_event_carries_the_user_the_session_and_the_php_reason() {
    let rig = Rig::default();

    rig.sign_out.sign_out(&caller(), CLIENT).await.unwrap();

    assert_eq!(
        payload(&rig)["data"],
        json!({"userId": USER_ID, "sessionId": SESSION_ID, "reason": "logout"})
    );
}

#[tokio::test]
async fn the_sign_out_is_audited_with_the_session_and_the_address() {
    let rig = Rig::default();

    rig.sign_out.sign_out(&caller(), CLIENT).await.unwrap();

    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::SessionRevoked);
    assert_eq!(
        events[0].subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
    assert_eq!(events[0].session_id, Some(Uuid::parse(SESSION_ID).unwrap()));
    assert_eq!(events[0].reason, Some("logout"));
    assert_eq!(events[0].client_ip, Some(CLIENT.parse().unwrap()));
}

#[tokio::test]
async fn a_session_that_is_gone_is_still_a_success() {
    let rig = Rig::over(FakeSignOut {
        missing: true,
        ..FakeSignOut::default()
    });

    assert!(rig.sign_out.sign_out(&caller(), CLIENT).await.is_ok());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_token_without_a_session_is_unauthenticated() {
    let rig = Rig::default();
    let without = Principal::new(USER_ID.to_owned(), None, vec!["ROLE_USER".to_owned()]);

    let error = rig.sign_out.sign_out(&without, CLIENT).await.unwrap_err();

    assert!(matches!(error, SignOutFailure::Unauthenticated));
    assert_eq!(error.to_string(), "Authentication required.");
    assert_eq!(rig.calls().len(), 0);
}

#[tokio::test]
async fn a_subject_that_is_not_a_user_id_is_unauthenticated() {
    let rig = Rig::default();
    let other = Principal::new(
        "someone".to_owned(),
        Some(SESSION_ID.to_owned()),
        vec!["ROLE_USER".to_owned()],
    );

    let error = rig.sign_out.sign_out(&other, CLIENT).await.unwrap_err();

    assert!(matches!(error, SignOutFailure::Unauthenticated));
}

#[tokio::test]
async fn a_failing_store_fails_the_sign_out_and_records_no_audit() {
    let rig = Rig::over(FakeSignOut {
        failing: true,
        ..FakeSignOut::default()
    });

    let error = rig.sign_out.sign_out(&caller(), CLIENT).await.unwrap_err();

    assert!(matches!(error, SignOutFailure::Failed(_)));
    assert_eq!(error.to_string(), "the sign-out failed");
    assert_eq!(rig.audit.events().len(), 0);
}

#[test]
fn a_session_that_is_not_a_uuid_is_left_out_of_the_audit_event() {
    let event = audit_event(
        Uuid::parse(USER_ID).unwrap(),
        Some("not-a-uuid"),
        RevocationReason::Logout.as_str(),
    );

    assert_eq!(event.session_id, None);
    assert_eq!(event.reason, Some("logout"));
}

#[test]
fn an_envelope_failure_is_a_failed_sign_out() {
    let error: SignOutFailure = shared_application::outbox::EnvelopeError::InvalidType.into();

    assert!(matches!(error, SignOutFailure::Failed(_)));
}

#[tokio::test]
async fn a_caller_whose_session_ended_signs_nothing_out() {
    for failing in [false, true] {
        let session = FoundSession {
            session: None,
            failing,
        };
        let rig = Rig::with_session(FakeSignOut::default(), session);

        let refused = rig.sign_out_all.sign_out_all(&caller(), CLIENT).await;

        assert_eq!(
            matches!(refused, Err(SignOutFailure::Unauthenticated)),
            !failing
        );
        assert!(refused.is_err());
        assert_eq!(rig.calls(), []);
        if failing {
            assert_eq!(rig.audit.events(), []);
        } else {
            assert_refused(&rig.audit, "unauthenticated");
        }
    }
}

#[tokio::test]
async fn a_sign_out_of_every_session_is_audited_when_it_ended_one() {
    for (revoked_sessions, lines) in [(0, 0), (1, 1), (3, 1)] {
        let rig = Rig::over(FakeSignOut {
            revoked_sessions,
            ..FakeSignOut::default()
        });

        rig.sign_out_all
            .sign_out_all(&caller(), CLIENT)
            .await
            .unwrap();

        let events = rig.audit.events();
        assert_eq!(events.len(), lines, "{revoked_sessions} sessions ended");
        assert!(events.iter().all(|event| {
            event.kind == AuditKind::SessionRevoked
                && event.reason == Some("user_initiated")
                && event.client_ip == Some(CLIENT.parse().unwrap())
        }));
    }
}
