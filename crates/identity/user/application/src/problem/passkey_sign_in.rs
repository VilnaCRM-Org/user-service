//! The problem documents of a failed passkey sign-in, shared by the REST and the GraphQL adapter.
//!
//! The details are the messages of the PHP exceptions (`UnauthorizedHttpException`,
//! `BadRequestHttpException` and `LockedHttpException`), which the PHP error handler passed through
//! untranslated, and the answers of the password sign-in for a locked account and an unavailable
//! lockout store.

use axum::http::StatusCode;
use shared_application::http::Problem;
use user_domain::passkey::PasskeyError;

use super::passkey_sign_up::{INVALID_CHALLENGE, INVALID_CREDENTIAL};
use super::sign_in::{ACCOUNT_LOCKED, SignInRejection, TEMPORARILY_UNAVAILABLE};
use crate::command::passkey_sign_in::PasskeySignInError;
use crate::problem::sign_in::INVALID_CREDENTIALS;

/// A failed passkey sign-in: its problem and the headers that go with the status, which are the
/// ones of a failed password sign-in.
pub type PasskeySignInRejection = SignInRejection;

fn detailed(status: StatusCode, detail: &'static str) -> Problem {
    Problem::new(status).with_detail(detail)
}

/// The rejection of a failed passkey sign-in: 400, 401, 423, 503, or the 500 problem, whose cause
/// is logged once.
#[must_use]
pub fn of_passkey_sign_in(error: PasskeySignInError) -> PasskeySignInRejection {
    let (problem, retry_after) = match error {
        PasskeySignInError::InvalidChallenge => {
            (detailed(StatusCode::UNAUTHORIZED, INVALID_CHALLENGE), None)
        }
        PasskeySignInError::InvalidCredential
        | PasskeySignInError::Passkey(PasskeyError::Rejected) => {
            (detailed(StatusCode::UNAUTHORIZED, INVALID_CREDENTIAL), None)
        }
        PasskeySignInError::CredentialsChanged => (
            detailed(StatusCode::UNAUTHORIZED, INVALID_CREDENTIALS),
            None,
        ),
        PasskeySignInError::Passkey(PasskeyError::BadRequest(detail)) => {
            (detailed(StatusCode::BAD_REQUEST, detail), None)
        }
        PasskeySignInError::Locked { retry_after } => (
            detailed(StatusCode::LOCKED, ACCOUNT_LOCKED),
            Some(retry_after),
        ),
        PasskeySignInError::Unavailable { retry_after } => (
            detailed(StatusCode::SERVICE_UNAVAILABLE, TEMPORARILY_UNAVAILABLE),
            Some(retry_after),
        ),
        failure @ (PasskeySignInError::Passkey(PasskeyError::Internal)
        | PasskeySignInError::Failed(_)) => (Problem::internal(&failure), None),
    };
    SignInRejection::new(problem, retry_after)
}

#[cfg(test)]
mod tests;
