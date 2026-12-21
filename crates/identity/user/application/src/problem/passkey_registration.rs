//! The problem documents of a failed passkey registration, shared by the REST and the GraphQL
//! adapter.
//!
//! The details are the messages of the PHP exceptions (`ConflictHttpException`,
//! `UnauthorizedHttpException` and `BadRequestHttpException`), which the PHP error handler passed
//! through untranslated, so there is no catalogue entry to translate.

use axum::http::StatusCode;
use shared_application::http::Problem;
use user_domain::passkey::PasskeyError;

use super::access_denied;
use super::passkey_sign_up::{
    CREDENTIAL_TAKEN, INVALID_CHALLENGE, INVALID_CREDENTIAL, PasskeySignUpRejection,
};
use super::update_user::of_step_up;
use crate::command::passkey_registration::{PasskeyRegistrationError, PasskeyRegistrationFailure};

/// The detail of the 401 document of a token that names no account.
pub const AUTHENTICATION_REQUIRED: &str = "Authentication required.";
/// The detail of the 403 document of an account that is not confirmed.
pub const ACCOUNT_UNCONFIRMED: &str = "Confirm your e-mail address before you register a passkey.";
/// The detail of the 400 document of an options request that has a body.
pub const NO_BODY_ACCEPTED: &str = "This operation does not accept request body content.";

/// A failed registration: the problem of a failed sign-up carries the same `Bearer` challenge
/// with a 401.
pub type PasskeyRegistrationRejection = PasskeySignUpRejection;

fn detailed(status: StatusCode, detail: &'static str) -> Problem {
    Problem::new(status).with_detail(detail)
}

/// The rejection of an options request that carries a body: 400.
#[must_use]
pub fn body_rejected() -> PasskeyRegistrationRejection {
    detailed(StatusCode::BAD_REQUEST, NO_BODY_ACCEPTED).into()
}

/// The rejection of a failed passkey registration: 400, 401, 403 (also for a sign-in that is not
/// recent), 409, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_passkey_registration(error: PasskeyRegistrationError) -> PasskeyRegistrationRejection {
    let problem = match error {
        PasskeyRegistrationError::Forbidden => access_denied(),
        PasskeyRegistrationError::Unauthenticated => {
            detailed(StatusCode::UNAUTHORIZED, AUTHENTICATION_REQUIRED)
        }
        PasskeyRegistrationError::AccountUnconfirmed => Problem::new(StatusCode::FORBIDDEN)
            .with_detail(ACCOUNT_UNCONFIRMED)
            .with_code(PasskeyRegistrationError::ACCOUNT_UNCONFIRMED_CODE),
        PasskeyRegistrationError::StepUp(refused) => of_step_up(&refused),
        PasskeyRegistrationError::CredentialTaken => {
            detailed(StatusCode::CONFLICT, CREDENTIAL_TAKEN)
        }
        PasskeyRegistrationError::InvalidChallenge => {
            detailed(StatusCode::UNAUTHORIZED, INVALID_CHALLENGE)
        }
        PasskeyRegistrationError::Passkey(PasskeyError::BadRequest(detail)) => {
            detailed(StatusCode::BAD_REQUEST, detail)
        }
        PasskeyRegistrationError::Passkey(PasskeyError::Rejected) => {
            detailed(StatusCode::UNAUTHORIZED, INVALID_CREDENTIAL)
        }
        failure @ (PasskeyRegistrationError::Passkey(PasskeyError::Internal)
        | PasskeyRegistrationError::Failed(
            PasskeyRegistrationFailure::Users(_)
            | PasskeyRegistrationFailure::Store(_)
            | PasskeyRegistrationFailure::Events(_)
            | PasskeyRegistrationFailure::Options(_),
        )) => Problem::internal(&failure),
    };
    problem.into()
}

#[cfg(test)]
mod tests;
