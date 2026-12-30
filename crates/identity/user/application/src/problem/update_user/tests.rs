use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse as _;
use shared_application::http::Problem;
use shared_domain::BusError;
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::profile::ProfileError;
use user_domain::user::UserRepositoryError;

use super::{UpdateRejection, of_update};
use crate::command::two_factor::TwoFactorError;
use crate::command::update_user::UpdateUserError;
use crate::step_up::StepUpError;

type Answer = (u16, Option<String>, Option<&'static str>, bool);

fn answer(error: BusError<UpdateUserError>) -> Answer {
    let rejection = of_update(error);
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

fn handler(error: UpdateUserError) -> Answer {
    answer(BusError::Handler(error))
}

#[test]
fn a_missing_user_and_a_foreign_record_are_the_404_and_the_403_problems() {
    assert_eq!(handler(UpdateUserError::NotFound).0, 404);
    let (status, detail, _, challenged) = handler(UpdateUserError::Forbidden);
    assert_eq!(status, 403);
    assert_eq!(detail.as_deref(), Some("Access Denied."));
    assert!(!challenged);
}

#[test]
fn a_wrong_current_password_is_the_400_problem_with_its_code_and_template() {
    let rejection = of_update(BusError::Handler(UpdateUserError::InvalidPassword));
    let problem = rejection.into_problem();

    assert_eq!(problem.status, 400);
    assert_eq!(problem.code(), Some("INVALID_PASSWORD"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.invalid-password")
    );
}

#[test]
fn a_stale_sign_in_is_a_403_with_the_reauthentication_code() {
    let (status, detail, code, challenged) = handler(UpdateUserError::StepUp(
        StepUpError::ReauthenticationRequired,
    ));

    assert_eq!(status, 403);
    assert_eq!(detail.as_deref(), Some("Re-authentication required."));
    assert_eq!(code, Some("REAUTHENTICATION_REQUIRED"));
    assert!(!challenged);
}

#[test]
fn a_missing_code_is_a_403_without_a_code() {
    let (status, detail, code, challenged) =
        handler(UpdateUserError::StepUp(StepUpError::CodeRequired));

    assert_eq!(status, 403);
    assert_eq!(detail.as_deref(), Some("Two-factor code required."));
    assert_eq!(code, None);
    assert!(!challenged);
}

#[test]
fn a_wrong_code_is_a_401_with_the_bearer_challenge() {
    let (status, detail, code, challenged) =
        handler(UpdateUserError::StepUp(StepUpError::CodeInvalid));

    assert_eq!(status, 401);
    assert_eq!(detail.as_deref(), Some("Invalid two-factor code."));
    assert_eq!(code, Some("TWO_FACTOR_CODE_INVALID"));
    assert!(challenged);
}

#[test]
fn a_locked_second_factor_is_a_423_with_its_code_and_no_challenge() {
    let (status, detail, code, challenged) =
        handler(UpdateUserError::StepUp(StepUpError::TooManyAttempts {
            retry_after: std::time::Duration::from_mins(15),
        }));

    assert_eq!(status, 423);
    assert_eq!(
        detail.as_deref(),
        Some("Too many two-factor attempts. Try again later.")
    );
    assert_eq!(code, Some("TWO_FACTOR_TOO_MANY_ATTEMPTS"));
    assert!(!challenged);
}

#[test]
fn a_failing_dependency_and_a_missing_handler_are_the_500_problem() {
    let failures = [
        handler(UpdateUserError::StepUp(StepUpError::Failed(
            TwoFactorError::AccessDenied,
        ))),
        handler(UpdateUserError::Users(UserRepositoryError::Unavailable)),
        handler(UpdateUserError::Store(ProfileError::Unavailable)),
        answer(BusError::NotRegistered {
            message: "UpdateUser",
        }),
    ];

    for (status, detail, _, _) in failures {
        assert_eq!((status, detail), (500, None));
    }
}

#[test]
fn a_problem_becomes_a_rejection_that_challenges_a_401_only() {
    let unauthorized = UpdateRejection::from(Problem::new(StatusCode::UNAUTHORIZED));
    let conflict = UpdateRejection::from(Problem::new(StatusCode::CONFLICT));

    assert!(
        unauthorized
            .into_response()
            .headers()
            .contains_key(WWW_AUTHENTICATE)
    );
    assert!(
        !conflict
            .into_response()
            .headers()
            .contains_key(WWW_AUTHENTICATE)
    );
}

#[test]
fn a_busy_hasher_of_the_step_up_is_a_503_with_retry_after() {
    let rejection = of_update(BusError::Handler(UpdateUserError::StepUp(
        StepUpError::Unavailable {
            retry_after: std::time::Duration::from_secs(1),
        },
    )));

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

#[test]
fn a_lock_by_wrong_passwords_is_the_423_of_the_sign_in_with_retry_after() {
    let rejection = of_update(BusError::Handler(UpdateUserError::Locked {
        retry_after: std::time::Duration::from_mins(15),
    }));

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 423);
    assert_eq!(
        problem.detail.as_deref(),
        Some("Account temporarily locked")
    );
    assert_eq!(response.headers()["retry-after"], "900");
    assert!(!response.headers().contains_key(WWW_AUTHENTICATE));
}

#[test]
fn an_unreachable_lockout_store_is_a_503_with_retry_after() {
    let rejection = of_update(BusError::Handler(UpdateUserError::Unavailable {
        retry_after: std::time::Duration::from_secs(5),
    }));

    let response = rejection.clone().into_response();
    let problem = rejection.into_problem();
    assert_eq!(problem.status, 503);
    assert_eq!(
        problem.detail.as_deref(),
        Some("The service is temporarily unavailable. Please try again later.")
    );
    assert_eq!(response.headers()["retry-after"], "5");
}

#[test]
fn a_used_up_mail_limit_is_a_429_with_its_code_and_retry_after() {
    let response = of_update(BusError::Handler(UpdateUserError::MailLimit(
        SignupMailLimitReached {
            scope: MailLimitScope::Recipient,
            retry_after: std::time::Duration::from_secs(90),
        },
    )))
    .into_response();

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()["retry-after"], "90");
}
