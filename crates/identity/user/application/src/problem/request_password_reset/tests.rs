use shared_application::outbox::EnvelopeError;
use shared_domain::BusError;
use user_domain::password_reset::{LimiterUnavailable, PasswordResetStoreError};
use user_domain::user::UserRepositoryError;

use super::of_request_password_reset;
use crate::command::request_password_reset::RequestPasswordResetError;

#[test]
fn an_address_that_asked_too_often_is_a_translated_429_with_its_code() {
    let problem =
        of_request_password_reset(BusError::Handler(RequestPasswordResetError::RateLimited));

    assert_eq!(problem.status, 429);
    assert_eq!(problem.code(), Some("PASSWORD_RESET_RATE_LIMITED"));
    let translation = problem.translation().expect("the detail is translated");
    assert_eq!(translation.key, "error.password-reset-rate-limit-exceeded");
}

#[test]
fn every_other_failure_is_the_internal_problem() {
    let failures = [
        RequestPasswordResetError::Limiter(LimiterUnavailable),
        RequestPasswordResetError::Users(UserRepositoryError::Unavailable),
        RequestPasswordResetError::Event(EnvelopeError::Time),
        RequestPasswordResetError::Store(PasswordResetStoreError),
    ];

    for failure in failures {
        let problem = of_request_password_reset(BusError::Handler(failure));

        assert_eq!(problem.status, 500);
        assert_eq!(problem.code(), None);
        assert!(problem.translation().is_none());
    }
}

#[test]
fn a_command_without_a_handler_is_the_internal_problem() {
    let problem = of_request_password_reset(BusError::NotRegistered {
        message: "RequestPasswordReset",
    });

    assert_eq!(problem.status, 500);
}
