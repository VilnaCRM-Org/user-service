use std::time::{Duration, SystemTime};

use crate::audit::doubles::assert_refused;
use shared_domain::AuditKind;
use user_domain::user::{UserRecord, UserRepository as _};

use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CLIENT, CODE, ENCRYPTED, FakeEnrollment, Parts, PrefixHasher, Rig, SESSION_ID, STEP, TOPIC,
    USER_ID, caller, now, user_record,
};

fn kinds(rig: &Rig) -> Vec<(AuditKind, Option<&'static str>)> {
    rig.audit
        .events()
        .into_iter()
        .map(|event| (event.kind, event.reason))
        .collect()
}

#[tokio::test]
async fn the_first_code_turns_two_factor_authentication_on_with_eight_recovery_codes() {
    let rig = Parts {
        enrollment: FakeEnrollment {
            revoked: 3,
            ..FakeEnrollment::default()
        },
        ..Parts::started()
    }
    .rig();

    let codes = rig.confirm.confirm(&caller(), CODE, CLIENT).await.unwrap();

    assert_eq!(codes.len(), 8);
    let enabled = rig.enrollment.enabled.lock().unwrap().clone();
    assert_eq!(enabled.len(), 1);
    let call = &enabled[0];
    assert!(call.user.two_factor_enabled);
    assert_eq!(call.user.two_factor_secret.as_deref(), Some(ENCRYPTED));
    assert_eq!(call.keep_session_id.as_deref(), Some(SESSION_ID));
    assert_eq!(call.at, now());
    assert_eq!(call.codes.len(), 8);
    for (plain, row) in codes.iter().zip(&call.codes) {
        assert_eq!(row.code_hash, format!("hash:{plain}"));
        assert_eq!(row.user_id, USER_ID);
    }
    let types: Vec<&str> = call
        .messages
        .iter()
        .map(|message| message.event_type.as_str())
        .collect();
    assert_eq!(
        types,
        ["user.two_factor_enabled", "user.all_sessions_revoked"]
    );
    assert!(call.messages.iter().all(|message| message.topic == TOPIC));
    assert!(call.messages.iter().all(|message| message.key == USER_ID));
    assert!(call.messages[1].payload.contains("\"revokedCount\":3"));
    assert!(
        call.messages[1]
            .payload
            .contains("\"reason\":\"two_factor_enabled\"")
    );
    assert!(
        call.messages
            .iter()
            .all(|message| !message.payload.contains("example.com"))
    );
    assert_eq!(
        kinds(&rig),
        [
            (AuditKind::TwoFactorSuccess, Some("setup")),
            (AuditKind::SessionRevoked, Some("two_factor_enabled")),
        ]
    );
}

#[tokio::test]
async fn the_confirmation_stores_the_matched_time_step_with_the_enabling() {
    let rig = Parts::started().rig();
    rig.confirm.confirm(&caller(), CODE, CLIENT).await.unwrap();

    let enabled = rig.enrollment.enabled.lock().unwrap().clone();
    assert_eq!(enabled[0].user.last_accepted_totp_timestep, Some(STEP));
    assert_eq!(*rig.store.last_step.lock().unwrap(), None);
}

#[tokio::test]
async fn a_stale_higher_watermark_of_the_old_secret_is_overwritten_not_kept() {
    let rig = Parts::of(UserRecord {
        last_accepted_totp_timestep: Some(STEP + 50),
        ..user_record(false, Some(ENCRYPTED))
    })
    .rig();

    rig.confirm.confirm(&caller(), CODE, CLIENT).await.unwrap();

    let enabled = rig.enrollment.enabled.lock().unwrap().clone();
    assert_eq!(enabled[0].user.last_accepted_totp_timestep, Some(STEP));
}

#[tokio::test]
async fn a_wrong_code_is_rejected_and_audited() {
    let rig = Parts::started().rig();

    let result = rig.confirm.confirm(&caller(), "000000", CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::CodeInvalid)));
    assert!(rig.enrollment.enabled.lock().unwrap().is_empty());
    assert_eq!(kinds(&rig), [(AuditKind::TwoFactorFailure, Some("setup"))]);
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_is_a_conflict() {
    let rig = Parts::enabled().rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::AlreadyEnabled)));
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_confirmation_that_lost_the_race_is_a_conflict_and_hands_out_no_codes() {
    let rig = Parts {
        enrollment: FakeEnrollment {
            already_enabled: true,
            ..FakeEnrollment::default()
        },
        ..Parts::started()
    }
    .rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::AlreadyEnabled)));
    assert!(rig.enrollment.enabled.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn an_account_without_a_secret_has_not_started_the_setup() {
    let rig = Parts::of(user_record(false, None)).rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::SetupNotInitiated)));
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let rig = Parts {
        users: test_support::users::InMemoryUsers::new(),
        ..Parts::started()
    }
    .rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}

#[tokio::test]
async fn a_hasher_that_fails_stores_nothing() {
    let rig = Parts {
        hasher: PrefixHasher {
            failing: true,
            ..PrefixHasher::default()
        },
        ..Parts::started()
    }
    .rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert!(rig.enrollment.enabled.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_store_that_fails_is_a_failure_without_an_audit_line() {
    let rig = Parts {
        enrollment: FakeEnrollment {
            failing: true,
            ..FakeEnrollment::default()
        },
        ..Parts::started()
    }
    .rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert_eq!(rig.audit.events().len(), 0);
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert!(!stored.is_two_factor_enabled());
}

#[tokio::test]
async fn an_event_that_cannot_be_written_stops_the_change() {
    let rig = Parts {
        now: SystemTime::UNIX_EPOCH - Duration::from_secs(1),
        ..Parts::started()
    }
    .rig();

    let result = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert!(rig.enrollment.enabled.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_confirmation_without_an_open_session_is_audited() {
    let mut parts = Parts::started();
    parts.sessions.session = None;
    let rig = parts.rig();

    let refused = rig.confirm.confirm(&caller(), CODE, CLIENT).await;

    assert!(refused.is_err());
    assert_refused(&rig.audit, "unauthenticated");
}
