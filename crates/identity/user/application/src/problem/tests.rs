use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use shared_application::outbox::EnvelopeError;
use shared_domain::BusError;
use user_domain::credential::HashingFailed;
use user_domain::deletion::AccountRemovalError;
use user_domain::user::UserRepositoryError;

use super::confirm_password_reset::of_confirm_password_reset;
use super::of_create;
use super::passkey_sign_up::of_passkey_sign_up;
use super::update_user::of_update;
use super::{ACCESS_DENIED, access_denied, of_delete, of_read};
use crate::command::confirm_password_reset::ConfirmPasswordResetError;
use crate::command::create_user::CreateUserError;
use crate::command::delete_user::UserDeletionError;
use crate::command::passkey_sign_up::{PasskeySignUpError, PasskeySignUpFailure};
use crate::command::set_password::SetPasswordError;
use crate::command::update_user::UpdateUserError;
use crate::error::UserReadError;
use crate::graphql::set_password::of_set_password;

#[test]
fn a_missing_user_is_the_404_problem() {
    let problem = of_read(BusError::Handler(UserReadError::NotFound));

    assert_eq!(problem.status, 404);
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.not.found.http")
    );
}

#[test]
fn another_users_record_is_the_403_problem() {
    let problem = of_read(BusError::Handler(UserReadError::Forbidden));

    assert_eq!(problem, access_denied());
    assert_eq!(problem.status, StatusCode::FORBIDDEN.as_u16());
    assert_eq!(problem.detail.as_deref(), Some(ACCESS_DENIED));
}

#[test]
fn an_unavailable_store_and_a_missing_handler_are_the_500_problem() {
    let store = of_read(BusError::Handler(UserReadError::Unavailable(
        UserRepositoryError::Unavailable,
    )));
    let handler = of_read(BusError::NotRegistered { message: "GetUser" });

    assert_eq!((store.status, store.detail), (500, None));
    assert_eq!((handler.status, handler.detail), (500, None));
}

#[test]
fn a_taken_address_is_the_409_problem_with_its_code() {
    use super::of_create;
    use crate::command::create_user::CreateUserError;

    let problem = of_create(BusError::Handler(CreateUserError::DuplicateEmail {
        email: "a@b.co".to_owned(),
    }));

    assert_eq!(problem.status, 409);
    assert_eq!(problem.code(), Some("EMAIL_ALREADY_REGISTERED"));
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("email.not.unique")
    );
}

#[test]
fn a_missing_user_is_the_404_problem_of_a_deletion() {
    let problem = of_delete(BusError::Handler(UserDeletionError::NotFound));

    assert_eq!(problem.status, 404);
    assert_eq!(
        problem.translation().map(|translation| translation.key),
        Some("error.not.found.http")
    );
}

#[test]
fn any_other_failure_of_a_registration_is_the_500_problem() {
    use super::of_create;
    use crate::command::create_user::CreateUserError;

    let store = of_create(BusError::Handler(CreateUserError::Store(
        UserRepositoryError::Unavailable,
    )));
    let missing = of_create(BusError::NotRegistered {
        message: "CreateUser",
    });

    assert_eq!((store.status, store.detail), (500, None));
    assert_eq!((missing.status, missing.detail), (500, None));
}

#[test]
fn another_users_account_is_the_403_problem_of_a_deletion() {
    let problem = of_delete(BusError::Handler(UserDeletionError::Forbidden));

    assert_eq!(problem, access_denied());
}

#[test]
fn a_failed_removal_and_a_missing_handler_are_the_500_problem_of_a_deletion() {
    let store = of_delete(BusError::Handler(UserDeletionError::Unavailable(
        UserRepositoryError::Unavailable,
    )));
    let removal = of_delete(BusError::Handler(UserDeletionError::Removal(
        AccountRemovalError::Unavailable,
    )));
    let event = of_delete(BusError::Handler(UserDeletionError::Event(
        EnvelopeError::Time,
    )));
    let handler = of_delete(BusError::NotRegistered {
        message: "DeleteUser",
    });

    for problem in [store, removal, event, handler] {
        assert_eq!((problem.status, problem.detail), (500, None));
    }
}

#[test]
fn a_refused_step_up_is_the_problem_of_the_step_up_for_a_deletion() {
    use crate::step_up::StepUpError;

    let stale = of_delete(BusError::Handler(UserDeletionError::StepUp(
        StepUpError::ReauthenticationRequired,
    )));
    let missing = of_delete(BusError::Handler(UserDeletionError::StepUp(
        StepUpError::CodeRequired,
    )));
    let wrong = of_delete(BusError::Handler(UserDeletionError::StepUp(
        StepUpError::CodeInvalid,
    )));

    assert_eq!(stale.status, 403);
    assert_eq!(missing.status, 403);
    assert_eq!(wrong.status, 401);
}

#[test]
fn a_locked_second_factor_is_the_423_problem_of_a_deletion() {
    use crate::step_up::StepUpError;

    let locked = of_delete(BusError::Handler(UserDeletionError::StepUp(
        StepUpError::TooManyAttempts {
            retry_after: std::time::Duration::from_secs(60),
        },
    )));

    assert_eq!(locked.status, 423);
}

#[test]
fn the_insufficient_scope_answer_names_the_scope_of_the_batch() {
    let response = super::insufficient_scope_users_create();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response
            .headers()
            .get(WWW_AUTHENTICATE)
            .and_then(|value| value.to_str().ok()),
        Some(
            format!(
                "Bearer error=\"insufficient_scope\", scope=\"{}\"",
                user_domain::access_token::SCOPE_USERS_CREATE
            )
            .as_str()
        )
    );
}

#[test]
fn a_hash_refused_as_busy_is_the_503_problem_of_a_write() {
    let busy = HashingFailed::busy;
    let problems = [
        of_create(BusError::Handler(CreateUserError::Hashing(busy()))),
        of_confirm_password_reset(BusError::Handler(
            ConfirmPasswordResetError::Hashing(busy()),
        )),
        of_set_password(BusError::Handler(SetPasswordError::Hashing(busy()))),
        of_update(BusError::Handler(UpdateUserError::Hashing(busy()))).into_problem(),
        of_passkey_sign_up(PasskeySignUpError::Failed(PasskeySignUpFailure::Hashing(
            busy(),
        )))
        .into_problem(),
    ];

    for problem in problems {
        assert_eq!(problem.status, 503);
    }
}
