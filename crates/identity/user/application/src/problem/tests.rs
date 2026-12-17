use axum::http::StatusCode;
use shared_domain::BusError;
use user_domain::user::UserRepositoryError;

use super::{ACCESS_DENIED, access_denied, of_read};
use crate::error::UserReadError;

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
