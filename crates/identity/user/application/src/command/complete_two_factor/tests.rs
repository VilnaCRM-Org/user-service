use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, SystemTime};

use futures_util::future::join_all;
use shared_domain::{AuditKind, AuditSubject, Uuid};
use test_support::log::LogRecorder;
use user_domain::session::SessionStore as _;

use super::doubles::{Failing, PENDING_ID, Parts, Rig, request, step};
use super::{CompleteTwoFactorError, CompleteTwoFactorFailure, Completed, warning_for};
use crate::command::sign_in::SignInFailure;
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CODE, ENCRYPTED, MemoryGuard, STEP, USER_ID, now, user_record,
};

fn user_id() -> Uuid {
    Uuid::parse(USER_ID).unwrap()
}

async fn complete(rig: &Rig, code: &str) -> Result<Completed, CompleteTwoFactorError> {
    rig.handler.complete(&request(PENDING_ID, code)).await
}

fn kinds(rig: &Rig) -> Vec<(AuditKind, Option<&'static str>)> {
    rig.audit
        .events()
        .iter()
        .map(|event| (event.kind, event.reason))
        .collect()
}

/// Every audit line of [`request`] names the address of its client.
fn assert_names_the_client(rig: &Rig) {
    for event in rig.audit.events() {
        assert_eq!(
            event.client_ip,
            Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))),
            "{event:?}"
        );
    }
}

/// Stores eight recovery codes `AAAA-0000` …, of which the first `used` are used.
fn with_codes(rig: &Rig, used: usize) {
    for index in 0..8 {
        rig.store.put(
            &format!("code-{index}"),
            &format!("AAAA-{index:04}"),
            index < used,
        );
    }
}

#[tokio::test]
async fn a_valid_totp_code_ends_the_step_and_opens_the_session() {
    let rig = Parts::pending(false).rig();

    let completed = complete(&rig, CODE).await.unwrap();

    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    let [session] = sessions.as_slice() else {
        panic!("expected one session, got {sessions:?}");
    };
    assert_eq!(
        completed.tokens.access_token,
        format!("jwt:{USER_ID}:{}", session.id)
    );
    assert_eq!(completed.tokens.refresh_token, "token-32");
    assert!(!completed.remember_me);
    assert_eq!(completed.recovery_codes_remaining, None);
    assert_eq!(completed.warning, None);
    assert_eq!(session.user_id, USER_ID);
    assert_eq!(session.ip_address, "203.0.113.7");
    assert_eq!(session.user_agent, "tests");
    assert_eq!(session.expires_at, rig.later(900));
    assert!(rig.sessions.step(PENDING_ID).is_none());
    assert_eq!(*rig.store.last_step.lock().unwrap(), Some(STEP));
    assert_eq!(rig.sessions.tokens.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn remember_me_of_the_first_factor_lasts_thirty_days() {
    let rig = Parts::pending(true).rig();

    let completed = complete(&rig, CODE).await.unwrap();

    assert!(completed.remember_me);
    let session = rig.sessions.sessions.lock().unwrap()[0].clone();
    assert!(session.remember_me);
    assert_eq!(session.expires_at, rig.later(2_592_000));
}

#[tokio::test]
async fn a_totp_completion_writes_the_two_factor_and_the_sign_in_success() {
    let rig = Parts::pending(false).rig();

    complete(&rig, CODE).await.unwrap();

    assert_eq!(
        kinds(&rig),
        vec![
            (AuditKind::TwoFactorSuccess, Some("totp")),
            (AuditKind::SigninSuccess, None),
        ]
    );
    let events = rig.audit.events();
    let session_id = Uuid::parse(&rig.sessions.sessions.lock().unwrap()[0].id).unwrap();
    for event in &events {
        assert_eq!(event.subject, AuditSubject::User(user_id()));
        assert_eq!(event.session_id, Some(session_id));
    }
    assert_names_the_client(&rig);
}

#[tokio::test]
async fn a_client_without_an_address_is_written_without_one() {
    let rig = Parts::pending(false).rig();
    let mut request = request(PENDING_ID, CODE);
    request.client.ip_address = "unknown".to_owned();

    rig.handler.complete(&request).await.unwrap();

    assert!(
        rig.audit
            .events()
            .iter()
            .all(|event| event.client_ip.is_none())
    );
}

#[tokio::test]
async fn a_totp_code_cannot_be_used_twice() {
    let rig = Parts::pending(false).rig();
    complete(&rig, CODE).await.unwrap();
    rig.sessions.pending.lock().unwrap().push(step(false));

    let second = complete(&rig, CODE).await;

    assert!(matches!(second, Err(CompleteTwoFactorError::CodeInvalid)));
    assert_eq!(rig.sessions.step(PENDING_ID).unwrap().failed_attempts, 1);
}

#[tokio::test]
async fn a_recovery_code_is_spent_and_few_codes_left_warn() {
    for (used, expected_remaining, expected_warning) in [
        (
            5,
            Some(2),
            Some("Only 2 recovery code(s) remaining. Regenerate soon."),
        ),
        (
            6,
            Some(1),
            Some("Only 1 recovery code(s) remaining. Regenerate soon."),
        ),
        (
            7,
            Some(0),
            Some("All recovery codes have been used. Regenerate immediately."),
        ),
    ] {
        let rig = Parts::pending(false).rig();
        with_codes(&rig, used);

        let completed = complete(&rig, &format!("AAAA-{used:04}")).await.unwrap();

        assert_eq!(completed.recovery_codes_remaining, expected_remaining);
        assert_eq!(completed.warning.as_deref(), expected_warning);
        assert_eq!(
            kinds(&rig),
            vec![
                (AuditKind::RecoveryCodeUsed, None),
                (AuditKind::TwoFactorSuccess, Some("recovery_code")),
                (AuditKind::SigninSuccess, None),
            ]
        );
        assert_names_the_client(&rig);
        assert!(rig.sessions.step(PENDING_ID).is_none());
    }
}

#[tokio::test]
async fn many_codes_left_give_no_warning_and_no_count() {
    let rig = Parts::pending(false).rig();
    with_codes(&rig, 0);

    let completed = complete(&rig, "AAAA-0000").await.unwrap();

    assert_eq!(completed.recovery_codes_remaining, None);
    assert_eq!(completed.warning, None);
    assert_eq!(
        rig.store
            .stored()
            .iter()
            .filter(|code| code.is_used())
            .count(),
        1
    );
}

#[tokio::test]
async fn a_used_recovery_code_is_a_wrong_code() {
    let rig = Parts::pending(false).rig();
    with_codes(&rig, 1);

    let result = complete(&rig, "AAAA-0000").await;

    assert!(matches!(result, Err(CompleteTwoFactorError::CodeInvalid)));
}

#[test]
fn the_warning_starts_at_two_codes() {
    assert_eq!(warning_for(3), None);
    assert!(warning_for(2).is_some());
    assert!(warning_for(0).is_some());
}

#[tokio::test]
async fn a_wrong_code_keeps_the_step_for_a_retry_and_is_audited() {
    let rig = Parts::pending(false).rig();

    let result = complete(&rig, "000000").await;

    assert!(matches!(result, Err(CompleteTwoFactorError::CodeInvalid)));
    assert_eq!(rig.sessions.step(PENDING_ID).unwrap().failed_attempts, 1);
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(
        kinds(&rig),
        vec![(AuditKind::TwoFactorFailure, Some("invalid_code"))]
    );
    assert_eq!(rig.audit.events()[0].subject, AuditSubject::User(user_id()));
    assert_names_the_client(&rig);
    assert!(complete(&rig, CODE).await.is_ok());
}

#[tokio::test]
async fn five_wrong_codes_end_the_step() {
    let rig = Parts::pending(false).rig();

    for _attempt in 0..5 {
        let result = complete(&rig, "000000").await;
        assert!(matches!(result, Err(CompleteTwoFactorError::CodeInvalid)));
    }
    let after = complete(&rig, CODE).await;

    assert_eq!(rig.sessions.step(PENDING_ID).unwrap().failed_attempts, 5);
    assert!(matches!(after, Err(CompleteTwoFactorError::SessionExpired)));
}

/// A wrong code that takes the last attempt while another request holds one that it then gives
/// back, unused, leaves the step with that attempt.
#[tokio::test]
async fn an_attempt_given_back_after_the_last_wrong_code_can_still_be_used() {
    let rig = Parts::pending(false).rig();
    let at = SystemTime::UNIX_EPOCH;
    for _attempt in 0..3 {
        complete(&rig, "000000").await.unwrap_err();
    }
    rig.sessions
        .reserve_pending_attempt(PENDING_ID, at, 5)
        .await
        .unwrap();

    let last = complete(&rig, "000000").await;
    rig.sessions
        .release_pending_attempt(PENDING_ID)
        .await
        .unwrap();

    assert!(matches!(last, Err(CompleteTwoFactorError::CodeInvalid)));
    assert!(complete(&rig, CODE).await.is_ok());
}

#[tokio::test]
async fn of_parallel_wrong_codes_only_the_maximum_are_checked() {
    let rig = Parts::pending(false).rig();

    let answers = join_all((0..20).map(|_request| complete(&rig, "000000"))).await;

    let checked = answers
        .iter()
        .filter(|answer| matches!(answer, Err(CompleteTwoFactorError::CodeInvalid)))
        .count();
    assert_eq!(checked, 5);
    assert_eq!(rig.sessions.step(PENDING_ID).unwrap().failed_attempts, 5);
}

#[tokio::test]
async fn a_step_that_used_up_its_attempts_is_expired_even_if_still_stored() {
    let mut used_up = step(false);
    used_up.failed_attempts = 5;
    let rig = Parts::with_user(user_record(true, Some(ENCRYPTED)), Some(used_up)).rig();

    let result = complete(&rig, CODE).await;

    assert!(matches!(
        result,
        Err(CompleteTwoFactorError::SessionExpired)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn attempts_that_parallel_requests_reserved_refuse_the_code_before_it_is_checked() {
    let mut used_up = step(false);
    used_up.failed_attempts = 5;
    let mut parts = Parts::with_user(user_record(true, Some(ENCRYPTED)), Some(used_up));
    parts.sessions.stale_snapshot = true;
    let rig = parts.rig();

    let result = complete(&rig, CODE).await;

    assert!(matches!(
        result,
        Err(CompleteTwoFactorError::SessionExpired)
    ));
    assert_eq!(
        *rig.store.last_step.lock().unwrap(),
        None,
        "the checker must not run for a step without an attempt left"
    );
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(kinds(&rig), vec![]);
}

#[tokio::test]
async fn the_fifth_attempt_with_the_right_code_still_opens_the_session() {
    let mut fourth = step(false);
    fourth.failed_attempts = 4;
    let rig = Parts::with_user(user_record(true, Some(ENCRYPTED)), Some(fourth)).rig();

    let result = complete(&rig, CODE).await;

    assert!(result.is_ok());
    assert!(rig.sessions.step(PENDING_ID).is_none());
}

#[tokio::test]
async fn an_unknown_or_ended_step_is_expired() {
    let mut ended = step(false);
    ended.expires_at = now().checked_sub(Duration::from_secs(1)).unwrap();
    for stored in [None, Some(ended)] {
        let rig = Parts::with_user(user_record(true, Some(ENCRYPTED)), stored).rig();

        let result = complete(&rig, CODE).await;

        assert!(matches!(
            result,
            Err(CompleteTwoFactorError::SessionExpired)
        ));
        assert_eq!(rig.audit.events().len(), 0);
    }
}

#[tokio::test]
async fn a_step_of_a_missing_account_or_of_one_without_two_factor_is_expired() {
    let mut other = step(false);
    other.user_id = "018dd6ba-e901-7a8c-b27d-65d122caca00".to_owned();
    for (user, stored) in [
        (user_record(true, Some(ENCRYPTED)), other),
        (user_record(false, None), step(false)),
    ] {
        let rig = Parts::with_user(user, Some(stored)).rig();

        let result = complete(&rig, CODE).await;

        assert!(matches!(
            result,
            Err(CompleteTwoFactorError::SessionExpired)
        ));
        assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_step_that_another_request_took_first_is_expired() {
    let mut parts = Parts::pending(false);
    parts.sessions.taken_first = true;
    let rig = parts.rig();

    let result = complete(&rig, CODE).await;

    assert!(matches!(
        result,
        Err(CompleteTwoFactorError::SessionExpired)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

fn is_failure(
    result: &Result<Completed, CompleteTwoFactorError>,
    expected: fn(&CompleteTwoFactorFailure) -> bool,
) -> bool {
    matches!(result, Err(CompleteTwoFactorError::Failed(failure)) if expected(failure))
}

#[tokio::test]
async fn a_failing_dependency_fails_the_completion() {
    for operation in [Failing::Find, Failing::Consume] {
        let mut parts = Parts::pending(false);
        parts.sessions.failing = Some(operation);
        let rig = parts.rig();

        let result = complete(&rig, CODE).await;

        assert!(
            is_failure(&result, |failure| matches!(
                failure,
                CompleteTwoFactorFailure::Sessions(_)
            )),
            "{operation:?}"
        );
    }
    let mut parts = Parts::pending(false);
    parts.users_fail = true;
    assert!(is_failure(
        &complete(&parts.rig(), CODE).await,
        |failure| matches!(failure, CompleteTwoFactorFailure::Users(_))
    ));
    let mut parts = Parts::pending(false);
    parts.store.failing = true;
    assert!(is_failure(
        &complete(&parts.rig(), CODE).await,
        |failure| matches!(
            failure,
            CompleteTwoFactorFailure::Code(TwoFactorError::Failed(_))
        )
    ));
}

#[tokio::test]
async fn a_failing_store_cannot_count_the_attempts() {
    let mut parts = Parts::pending(false);
    parts.sessions.failing = Some(Failing::CountFailure);
    assert!(is_failure(
        &complete(&parts.rig(), "000000").await,
        |failure| matches!(failure, CompleteTwoFactorFailure::Sessions(_))
    ));
}

#[tokio::test]
async fn a_session_that_cannot_be_opened_fails_the_completion() {
    for operation in [Failing::InsertSession, Failing::InsertToken] {
        let mut parts = Parts::pending(false);
        parts.sessions.failing = Some(operation);

        let result = complete(&parts.rig(), CODE).await;

        assert!(
            is_failure(&result, |failure| matches!(
                failure,
                CompleteTwoFactorFailure::Issue(SignInFailure::Sessions(_))
            )),
            "{operation:?}"
        );
    }
}

#[tokio::test]
async fn a_store_that_cannot_count_the_codes_fails_the_completion() {
    let mut parts = Parts::pending(false);
    parts.count_fails = true;
    let rig = parts.rig();
    with_codes(&rig, 0);

    let result = complete(&rig, "AAAA-0000").await;

    assert!(is_failure(&result, |failure| matches!(
        failure,
        CompleteTwoFactorFailure::Store(_)
    )));
}

#[test]
fn the_request_does_not_show_the_code() {
    let shown = format!("{:?}", request("pending-secret", "654321"));

    assert!(
        !shown.contains("pending-secret") && !shown.contains("654321"),
        "{shown}"
    );
}

#[tokio::test]
async fn a_request_that_lost_the_step_does_not_spend_the_recovery_code() {
    let mut parts = Parts::pending(false);
    parts.sessions.taken_first = true;
    let rig = parts.rig();
    with_codes(&rig, 0);

    let result = complete(&rig, "AAAA-0003").await;

    assert!(matches!(
        result,
        Err(CompleteTwoFactorError::SessionExpired)
    ));
    assert!(rig.store.stored().iter().all(|code| !code.is_used()));
}

#[tokio::test]
async fn a_recovery_code_that_a_parallel_request_spent_first_is_a_wrong_code() {
    let mut parts = Parts::pending(false);
    parts.store.lose_race = true;
    let rig = parts.rig();
    with_codes(&rig, 0);

    let result = complete(&rig, "AAAA-0003").await;

    assert!(matches!(result, Err(CompleteTwoFactorError::CodeInvalid)));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_store_fails_the_check_of_a_recovery_code() {
    let mut parts = Parts::pending(false);
    parts.store.failing = true;

    assert!(is_failure(
        &complete(&parts.rig(), "AAAA-0003").await,
        |failure| matches!(
            failure,
            CompleteTwoFactorFailure::Code(TwoFactorError::Failed(_))
        )
    ));
}

#[tokio::test]
async fn a_store_that_fails_to_spend_a_recovery_code_fails_the_completion() {
    let mut parts = Parts::pending(false);
    parts.store.marking_fails = true;
    let rig = parts.rig();
    with_codes(&rig, 0);

    assert!(is_failure(
        &complete(&rig, "AAAA-0003").await,
        |failure| matches!(
            failure,
            CompleteTwoFactorFailure::Code(TwoFactorError::Failed(_))
        )
    ));
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_completion_never_uses() {
    test_support::exercise::session_store(&super::doubles::PendingSessions::default()).await;
    test_support::exercise::user_repository(&super::doubles::UnavailableUsers).await;
}

/// A rig whose account locks its second factor after `limit` wrong codes, with the pending steps
/// `pending-1` to `pending-3` of the account.
fn rig_with_three_steps(limit: u32) -> Rig {
    let mut parts = Parts::pending(false);
    parts.guard = MemoryGuard::new(limit);
    let rig = parts.rig();
    for id in ["pending-2", "pending-3"] {
        let mut step = step(false);
        step.id = id.to_owned();
        rig.sessions.pending.lock().unwrap().push(step);
    }
    rig
}

async fn complete_step(
    rig: &Rig,
    step: &str,
    code: &str,
) -> Result<Completed, CompleteTwoFactorError> {
    rig.handler.complete(&request(step, code)).await
}

#[tokio::test]
async fn wrong_codes_across_pending_steps_lock_the_second_factor_of_the_account() {
    let rig = rig_with_three_steps(3);

    let first = complete_step(&rig, "pending-1", "000000").await;
    let second = complete_step(&rig, "pending-2", "000000").await;
    let locking = complete_step(&rig, "pending-3", "000000").await;
    let correct = complete_step(&rig, "pending-1", CODE).await;

    assert!(matches!(first, Err(CompleteTwoFactorError::CodeInvalid)));
    assert!(matches!(second, Err(CompleteTwoFactorError::CodeInvalid)));
    assert!(matches!(
        locking,
        Err(CompleteTwoFactorError::Locked { retry_after }) if retry_after == Duration::from_mins(15)
    ));
    assert!(matches!(
        correct,
        Err(CompleteTwoFactorError::Locked { .. })
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(*rig.store.last_step.lock().unwrap(), None);
    assert_eq!(rig.queue.messages.lock().unwrap().len(), 1);
    let reasons: Vec<_> = kinds(&rig)
        .into_iter()
        .map(|(_kind, reason)| reason)
        .collect();
    assert_eq!(
        reasons,
        [
            Some("invalid_code"),
            Some("invalid_code"),
            Some("locked"),
            Some("locked")
        ]
    );
    assert_names_the_client(&rig);
}

#[tokio::test]
async fn a_correct_code_on_any_step_forgets_the_wrong_codes_of_the_account() {
    let rig = rig_with_three_steps(3);
    complete_step(&rig, "pending-1", "000000")
        .await
        .unwrap_err();
    complete_step(&rig, "pending-2", "000000")
        .await
        .unwrap_err();

    complete_step(&rig, "pending-3", CODE).await.unwrap();

    assert_eq!(rig.guard.failures(), 0);
    assert!(!rig.guard.is_set());
}

#[tokio::test]
async fn the_error_of_the_lock_has_a_stable_code() {
    assert_eq!(
        CompleteTwoFactorError::LOCKED_CODE,
        "TWO_FACTOR_TOO_MANY_ATTEMPTS"
    );
    let error = CompleteTwoFactorError::Locked {
        retry_after: Duration::from_secs(1),
    };
    assert_eq!(
        error.to_string(),
        "Too many two-factor attempts. Try again later."
    );
}

#[tokio::test]
async fn a_busy_hasher_is_a_retryable_error_that_keeps_the_step_and_the_code() {
    let mut parts = Parts::pending(false);
    parts.hasher.busy = true;
    let rig = parts.rig();
    with_codes(&rig, 0);

    // More tries than a step has attempts: a busy answer uses none of them up.
    for _ in 0..6 {
        let result = complete(&rig, "AAAA-0003").await;

        assert!(matches!(
            result,
            Err(CompleteTwoFactorError::Unavailable { retry_after }) if retry_after == Duration::from_secs(1)
        ));
    }

    assert_eq!(rig.sessions.step(PENDING_ID).unwrap().failed_attempts, 0);
}

#[tokio::test]
async fn a_release_that_fails_is_logged_and_the_answer_stays_busy() {
    let (log, _guard) = LogRecorder::install();
    let mut parts = Parts::pending(false);
    parts.hasher.busy = true;
    parts.sessions.failing = Some(Failing::Release);
    let rig = parts.rig();
    with_codes(&rig, 0);

    let result = complete(&rig, "AAAA-0003").await;

    assert!(matches!(
        result,
        Err(CompleteTwoFactorError::Unavailable { .. })
    ));
    assert_eq!(log.lines().len(), 1);
}

#[tokio::test]
async fn a_completion_that_a_password_change_overtakes_opens_no_session() {
    let mut parts = Parts::with_user(user_record(true, Some(ENCRYPTED)), Some(step(false)));
    parts.sessions.failing = Some(Failing::PasswordChanged);
    let rig = parts.rig();

    let refused = complete(&rig, CODE).await;

    assert!(matches!(
        refused,
        Err(CompleteTwoFactorError::CredentialsChanged)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}
