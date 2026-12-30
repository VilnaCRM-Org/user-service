//! The problem documents of a failed passkey sign-up, shared by the REST and the GraphQL adapter.
//!
//! The details are the messages of the PHP exceptions (`ConflictHttpException`,
//! `UnauthorizedHttpException` and `BadRequestHttpException`), which the PHP error handler passed
//! through untranslated.

use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::passkey_sign_up::{PasskeySignUpError, PasskeySignUpFailure};
use crate::problem::{hasher_busy, signup_mail_limit};
use user_domain::passkey::PasskeyError;

/// The detail of the 409 document of an address that an account owns.
pub const EMAIL_TAKEN: &str = "Email is already registered.";
/// The detail of the 409 document of a credential that is stored already.
pub const CREDENTIAL_TAKEN: &str = "Passkey credential is already registered.";
/// The detail of the 401 document of a challenge that is not usable.
pub const INVALID_CHALLENGE: &str = "Invalid or expired passkey challenge.";
/// The detail of the 401 document of a credential that does not verify.
pub const INVALID_CREDENTIAL: &str = "Invalid passkey credential.";

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed passkey sign-up: its problem, with the challenge that goes with a 401.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeySignUpRejection {
    problem: Problem,
}

impl PasskeySignUpRejection {
    /// The problem document.
    #[must_use]
    pub const fn problem(&self) -> &Problem {
        &self.problem
    }

    /// The problem document, for the GraphQL adapter, which has no headers.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        self.problem
    }
}

impl From<Problem> for PasskeySignUpRejection {
    fn from(problem: Problem) -> Self {
        Self { problem }
    }
}

impl IntoResponse for PasskeySignUpRejection {
    fn into_response(self) -> Response {
        let challenge = self.problem.status == StatusCode::UNAUTHORIZED.as_u16();
        let mut response = self.problem.into_response();
        if challenge {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static(BEARER));
        }
        response
    }
}

fn detailed(status: StatusCode, detail: &'static str) -> Problem {
    Problem::new(status).with_detail(detail)
}

/// The rejection of a failed passkey sign-up: 400, 401, 409, 429, or the 500 problem, whose cause is
/// logged once.
#[must_use]
pub fn of_passkey_sign_up(error: PasskeySignUpError) -> PasskeySignUpRejection {
    let problem = match error {
        PasskeySignUpError::EmailTaken => detailed(StatusCode::CONFLICT, EMAIL_TAKEN),
        PasskeySignUpError::CredentialTaken => detailed(StatusCode::CONFLICT, CREDENTIAL_TAKEN),
        PasskeySignUpError::MailLimit(reached) => signup_mail_limit(reached),
        PasskeySignUpError::InvalidChallenge => {
            detailed(StatusCode::UNAUTHORIZED, INVALID_CHALLENGE)
        }
        PasskeySignUpError::Passkey(PasskeyError::BadRequest(detail)) => {
            detailed(StatusCode::BAD_REQUEST, detail)
        }
        PasskeySignUpError::Passkey(PasskeyError::Rejected) => {
            detailed(StatusCode::UNAUTHORIZED, INVALID_CREDENTIAL)
        }
        PasskeySignUpError::Failed(PasskeySignUpFailure::Hashing(ref cause)) if cause.is_busy() => {
            hasher_busy()
        }
        failure @ (PasskeySignUpError::Passkey(PasskeyError::Internal)
        | PasskeySignUpError::Failed(
            PasskeySignUpFailure::Users(_)
            | PasskeySignUpFailure::Challenges(_)
            | PasskeySignUpFailure::Store(_)
            | PasskeySignUpFailure::Hashing(_)
            | PasskeySignUpFailure::Event(_)
            | PasskeySignUpFailure::Signing(_)
            | PasskeySignUpFailure::Options(_),
        )) => Problem::internal(&failure),
    };
    PasskeySignUpRejection { problem }
}

#[cfg(test)]
mod tests;
