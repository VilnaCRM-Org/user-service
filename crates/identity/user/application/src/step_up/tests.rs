use std::time::Duration;

use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::User;

use super::StepUpError;
use super::doubles::{busy_hasher, recent, step_up};
use crate::command::regenerate_recovery_codes::SUDO_MODE_TTL;
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CODE, ENCRYPTED, MemoryStore, USER_ID, caller, user_record,
};

fn user(enabled: bool) -> User {
    User::restore(user_record(enabled, Some(ENCRYPTED)))
}

#[tokio::test]
async fn a_recent_sign_in_passes_up_to_the_edge_of_the_window() {
    for age in [Duration::from_secs(10), SUDO_MODE_TTL] {
        let check = step_up(Some(age), MemoryStore::default(), false);

        assert!(check.assert_recent_sign_in(&caller()).await.is_ok());
    }
}

#[tokio::test]
async fn an_older_unknown_or_missing_session_must_sign_in_again() {
    let old = step_up(
        Some(SUDO_MODE_TTL + Duration::from_secs(1)),
        MemoryStore::default(),
        false,
    );
    let unknown = step_up(None, MemoryStore::default(), false);
    let without_session = Principal::new(USER_ID.to_owned(), None, vec![ROLE_USER.to_owned()]);

    for (check, principal) in [
        (&old, caller()),
        (&unknown, caller()),
        (&recent(), without_session),
    ] {
        assert!(matches!(
            check.assert_recent_sign_in(&principal).await,
            Err(StepUpError::ReauthenticationRequired)
        ));
    }
}

#[tokio::test]
async fn only_an_active_session_counts_as_signed_in() {
    assert!(recent().assert_signed_in(&caller()).await.is_ok());

    let ended = step_up(None, MemoryStore::default(), false);
    assert!(matches!(
        ended.assert_signed_in(&caller()).await,
        Err(StepUpError::ReauthenticationRequired)
    ));

    let failing = step_up(None, MemoryStore::default(), true);
    assert!(matches!(
        failing.assert_signed_in(&caller()).await,
        Err(StepUpError::Failed(_))
    ));
}

#[tokio::test]
async fn a_failing_session_store_is_a_failure() {
    let check = step_up(None, MemoryStore::default(), true);

    assert!(matches!(
        check.assert_recent_sign_in(&caller()).await,
        Err(StepUpError::Failed(_))
    ));
}

#[tokio::test]
async fn an_account_without_two_factor_needs_no_code() {
    assert!(
        recent()
            .assert_second_factor(&user(false), None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn an_account_with_two_factor_needs_a_code() {
    for code in [None, Some("")] {
        assert!(matches!(
            recent().assert_second_factor(&user(true), code).await,
            Err(StepUpError::CodeRequired)
        ));
    }
}

#[tokio::test]
async fn a_valid_code_is_spent_and_cannot_be_used_twice() {
    let check = recent();
    let account = user(true);

    assert!(
        check
            .assert_second_factor(&account, Some(CODE))
            .await
            .is_ok()
    );
    assert!(matches!(
        check.assert_second_factor(&account, Some(CODE)).await,
        Err(StepUpError::CodeInvalid)
    ));
}

#[tokio::test]
async fn a_wrong_code_is_invalid() {
    assert!(matches!(
        recent()
            .assert_second_factor(&user(true), Some("000000"))
            .await,
        Err(StepUpError::CodeInvalid)
    ));
}

#[tokio::test]
async fn a_failing_store_is_a_failure_of_the_code_check() {
    let store = MemoryStore {
        failing: true,
        ..MemoryStore::default()
    };
    let check = step_up(Some(Duration::from_secs(10)), store, false);

    assert!(matches!(
        check.assert_second_factor(&user(true), Some(CODE)).await,
        Err(StepUpError::Failed(_))
    ));
}

#[tokio::test]
async fn the_step_up_checks_the_sign_in_before_the_code() {
    let stale = step_up(None, MemoryStore::default(), false);

    assert!(matches!(
        stale.assert_step_up(&caller(), &user(true), None).await,
        Err(StepUpError::ReauthenticationRequired)
    ));
    assert!(matches!(
        recent().assert_step_up(&caller(), &user(true), None).await,
        Err(StepUpError::CodeRequired)
    ));
    assert!(
        recent()
            .assert_step_up(&caller(), &user(true), Some(CODE))
            .await
            .is_ok()
    );
}

#[test]
fn the_errors_carry_the_php_messages() {
    assert_eq!(
        StepUpError::ReauthenticationRequired.to_string(),
        "Re-authentication required."
    );
    assert_eq!(
        StepUpError::CodeRequired.to_string(),
        "Two-factor code required."
    );
    assert_eq!(
        StepUpError::CodeInvalid.to_string(),
        "Invalid two-factor code."
    );
}

#[tokio::test]
async fn ten_wrong_codes_lock_the_second_factor_of_the_account_for_the_step_up_too() {
    let checks = recent();
    let user = user(true);

    for _attempt in 0..9 {
        let result = checks.assert_second_factor(&user, Some("000000")).await;
        assert!(matches!(result, Err(StepUpError::CodeInvalid)));
    }
    let locking = checks.assert_second_factor(&user, Some("000000")).await;
    let correct = checks.assert_second_factor(&user, Some(CODE)).await;

    assert!(matches!(
        locking,
        Err(StepUpError::TooManyAttempts { retry_after }) if retry_after == Duration::from_mins(15)
    ));
    assert!(matches!(correct, Err(StepUpError::TooManyAttempts { .. })));
}

#[test]
fn a_locked_second_factor_is_a_step_up_error_of_its_own() {
    let error = StepUpError::from(TwoFactorError::TooManyAttempts {
        retry_after: Duration::from_secs(5),
    });

    assert!(matches!(
        error,
        StepUpError::TooManyAttempts { retry_after } if retry_after == Duration::from_secs(5)
    ));
    assert_eq!(
        error.to_string(),
        "Too many two-factor attempts. Try again later."
    );
    assert_eq!(error.refusal(), Some("second_factor_locked"));
}

#[tokio::test]
async fn a_busy_hasher_is_a_retryable_step_up_error() {
    let result = busy_hasher()
        .assert_second_factor(&user(true), Some("AAAA-0001"))
        .await;

    assert!(matches!(
        result,
        Err(StepUpError::Unavailable { retry_after }) if retry_after == Duration::from_secs(1)
    ));
}
