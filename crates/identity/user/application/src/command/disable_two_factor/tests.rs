use shared_domain::AuditKind;
use test_support::users::InMemoryUsers;

use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CLIENT, CODE, FakeEnrollment, MemoryGuard, MemoryStore, Parts, Rig, STEP, TOPIC, USER_ID,
    caller,
};

fn kinds(rig: &Rig) -> Vec<(AuditKind, Option<&'static str>)> {
    rig.audit
        .events()
        .into_iter()
        .map(|event| (event.kind, event.reason))
        .collect()
}

#[tokio::test]
async fn a_totp_code_turns_two_factor_authentication_off_and_is_spent() {
    let rig = Parts::enabled().rig();

    rig.disable.disable(&caller(), CODE, CLIENT).await.unwrap();

    let disabled = rig.enrollment.disabled.lock().unwrap().clone();
    assert_eq!(disabled.len(), 1);
    let (record, messages) = &disabled[0];
    assert!(!record.two_factor_enabled);
    assert_eq!(record.two_factor_secret, None);
    assert_eq!(record.last_accepted_totp_timestep, None);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].event_type, "user.two_factor_disabled");
    assert_eq!(messages[0].topic, TOPIC);
    assert_eq!(messages[0].key, USER_ID);
    assert_eq!(*rig.store.last_step.lock().unwrap(), Some(STEP));
    assert_eq!(
        kinds(&rig),
        [(AuditKind::TwoFactorSuccess, Some("disable"))]
    );
}

#[tokio::test]
async fn a_recovery_code_does_as_well_and_is_audited() {
    let rig = Parts {
        store: MemoryStore::default(),
        ..Parts::enabled()
    }
    .rig();
    rig.store.put("r1", "AAAA-0001", false);

    rig.disable
        .disable(&caller(), "AAAA-0001", CLIENT)
        .await
        .unwrap();

    assert!(rig.store.stored()[0].is_used());
    assert_eq!(
        kinds(&rig),
        [
            (AuditKind::RecoveryCodeUsed, None),
            (AuditKind::TwoFactorSuccess, Some("disable")),
        ]
    );
}

#[tokio::test]
async fn a_wrong_code_is_rejected_and_audited() {
    let rig = Parts::enabled().rig();

    let result = rig.disable.disable(&caller(), "000000", CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::CodeInvalid)));
    assert!(rig.enrollment.disabled.lock().unwrap().is_empty());
    assert_eq!(
        kinds(&rig),
        [(AuditKind::TwoFactorFailure, Some("disable"))]
    );
}

#[tokio::test]
async fn a_failing_code_store_is_not_audited_as_a_refused_code() {
    let rig = Parts {
        store: MemoryStore {
            failing: true,
            ..MemoryStore::default()
        },
        ..Parts::enabled()
    }
    .rig();

    let result = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert_eq!(kinds(&rig).len(), 0);
}

#[tokio::test]
async fn an_account_without_two_factor_authentication_is_forbidden() {
    let rig = Parts::started().rig();

    let result = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::NotEnabled)));
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::enabled()
    }
    .rig();

    let result = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}

#[tokio::test]
async fn a_store_that_fails_is_a_failure_without_a_success_line() {
    let rig = Parts {
        enrollment: FakeEnrollment {
            failing: true,
            ..FakeEnrollment::default()
        },
        ..Parts::enabled()
    }
    .rig();

    let result = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert_eq!(kinds(&rig).len(), 0);
}

#[tokio::test]
async fn an_event_that_cannot_be_written_stops_the_change() {
    let rig = Parts {
        now: std::time::SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1),
        ..Parts::enabled()
    }
    .rig();

    let result = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    assert!(rig.enrollment.disabled.lock().unwrap().is_empty());
}

#[tokio::test]
async fn wrong_codes_lock_the_second_factor_and_a_correct_code_cannot_disable_it() {
    let rig = Parts {
        guard: MemoryGuard::new(2),
        ..Parts::enabled()
    }
    .rig();

    let first = rig.disable.disable(&caller(), "000000", CLIENT).await;
    let locking = rig.disable.disable(&caller(), "111111", CLIENT).await;
    let correct = rig.disable.disable(&caller(), CODE, CLIENT).await;

    assert!(matches!(first, Err(TwoFactorError::CodeInvalid)));
    assert!(matches!(
        locking,
        Err(TwoFactorError::TooManyAttempts { .. })
    ));
    assert!(matches!(
        correct,
        Err(TwoFactorError::TooManyAttempts { .. })
    ));
    assert!(rig.enrollment.disabled.lock().unwrap().is_empty());
    assert_eq!(*rig.store.last_step.lock().unwrap(), None);
    let locked: Vec<_> = rig
        .audit
        .events()
        .iter()
        .filter(|event| event.reason == Some("second_factor_locked"))
        .map(|event| (event.kind, event.client_ip))
        .collect();
    let refused = (AuditKind::AccountChangeRefused, CLIENT.parse().ok());
    assert_eq!(locked, [refused; 2]);
    assert_eq!(rig.queue.messages.lock().unwrap().len(), 1);
    assert!(rig.guard.is_set());
}
