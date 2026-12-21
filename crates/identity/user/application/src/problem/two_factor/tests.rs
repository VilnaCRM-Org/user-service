use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use user_domain::session::SessionStoreError;

use super::of_two_factor;
use crate::command::two_factor::TwoFactorError;

fn answer(error: &TwoFactorError) -> (u16, Option<String>, Option<&'static str>, bool) {
    let rejection = of_two_factor(error);
    let problem = rejection.clone().into_problem();
    let challenged = rejection
        .into_response()
        .headers()
        .contains_key(WWW_AUTHENTICATE);
    (
        problem.status,
        problem.detail.clone(),
        problem.code(),
        challenged,
    )
}

#[test]
fn a_missing_account_is_a_401_with_the_bearer_challenge_and_no_code() {
    let (status, detail, code, challenged) = answer(&TwoFactorError::AuthenticationRequired);

    assert_eq!(status, 401);
    assert_eq!(detail.as_deref(), Some("Authentication required."));
    assert_eq!(code, None);
    assert!(challenged);
}

#[test]
fn a_token_without_the_user_role_is_a_403_with_the_access_control_wording() {
    let (status, detail, code, challenged) = answer(&TwoFactorError::AccessDenied);

    assert_eq!(status, 403);
    assert_eq!(detail.as_deref(), Some("Access Denied."));
    assert_eq!(code, None);
    assert!(!challenged);
}

#[test]
fn each_domain_failure_has_its_status_message_and_code() {
    for (error, status, detail, code, challenged) in [
        (
            TwoFactorError::AccountUnconfirmed,
            403,
            "Confirm your e-mail address before you set up two-factor authentication.",
            "account_unconfirmed",
            false,
        ),
        (
            TwoFactorError::AlreadyEnabled,
            409,
            "Two-factor authentication is already enabled.",
            "TWO_FACTOR_ALREADY_ENABLED",
            false,
        ),
        (
            TwoFactorError::NotEnabled,
            403,
            "Two-factor authentication is not enabled.",
            "TWO_FACTOR_NOT_ENABLED",
            false,
        ),
        (
            TwoFactorError::SetupNotInitiated,
            401,
            "Two-factor setup not initiated.",
            "TWO_FACTOR_SETUP_NOT_INITIATED",
            true,
        ),
        (
            TwoFactorError::CodeInvalid,
            401,
            "Invalid two-factor code.",
            "TWO_FACTOR_CODE_INVALID",
            true,
        ),
        (
            TwoFactorError::ReauthenticationRequired,
            403,
            "Re-authentication required.",
            "REAUTHENTICATION_REQUIRED",
            false,
        ),
    ] {
        let answered = answer(&error);

        assert_eq!(
            answered,
            (status, Some(detail.to_owned()), Some(code), challenged)
        );
    }
}

#[test]
fn another_failure_is_the_500_problem_without_headers() {
    let (status, _detail, code, challenged) = answer(&TwoFactorError::from(SessionStoreError));

    assert_eq!(status, 500);
    assert_eq!(code, None);
    assert!(!challenged);
}

#[test]
fn a_locked_second_factor_is_a_423_with_retry_after_and_its_code() {
    let error = TwoFactorError::TooManyAttempts {
        retry_after: std::time::Duration::from_millis(900_500),
    };

    let rejection = of_two_factor(&error);

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 423);
    assert_eq!(
        problem.detail.as_deref(),
        Some("Too many two-factor attempts. Try again later.")
    );
    assert_eq!(problem.code(), Some("TWO_FACTOR_TOO_MANY_ATTEMPTS"));
    assert_eq!(response.headers()["retry-after"], "901");
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}

#[test]
fn the_other_refusals_carry_no_retry_after() {
    let response = of_two_factor(&TwoFactorError::CodeInvalid).into_response();

    assert!(!response.headers().contains_key("retry-after"));
}

#[test]
fn a_busy_hasher_is_a_503_with_retry_after_and_no_challenge() {
    let rejection = of_two_factor(&TwoFactorError::Unavailable {
        retry_after: std::time::Duration::from_secs(1),
    });

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 503);
    assert_eq!(
        problem.detail.as_deref(),
        Some("The service is temporarily unavailable. Please try again later.")
    );
    assert_eq!(response.headers()["retry-after"], "1");
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}
