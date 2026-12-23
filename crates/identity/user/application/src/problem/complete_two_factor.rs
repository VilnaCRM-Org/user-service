//! The problem documents of a failed completion of a sign-in, shared by the REST and the GraphQL
//! adapter.

use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::complete_two_factor::CompleteTwoFactorError;
use crate::problem::sign_in::{INVALID_CREDENTIALS, TEMPORARILY_UNAVAILABLE, retry_after_seconds};

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed completion: its problem, which answers 401 with the `Bearer` challenge where PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteRejection(Problem, Option<Duration>);

impl CompleteRejection {
    /// The problem document, for the GraphQL adapter, which has no headers.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        self.0
    }
}

impl IntoResponse for CompleteRejection {
    fn into_response(self) -> Response {
        let challenge = self.0.status == StatusCode::UNAUTHORIZED.as_u16();
        let wait = self.1;
        let mut response = self.0.into_response();
        if let Some(wait) = wait {
            response
                .headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(retry_after_seconds(wait)));
        }
        if challenge {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static(BEARER));
        }
        response
    }
}

fn unauthorized(error: &CompleteTwoFactorError, code: &'static str) -> Problem {
    Problem::new(StatusCode::UNAUTHORIZED)
        .with_detail(error.to_string())
        .with_code(code)
}

/// The rejection of a failed completion: 401, 423 or 503, the last two with `Retry-After`, or the
/// 500 problem, whose cause is logged once.
///
/// 401 answers a step or a code that is not valid, 423 a locked second factor and 503 a full queue
/// of the hasher.
#[must_use]
pub fn of_complete(error: &CompleteTwoFactorError) -> CompleteRejection {
    let problem = match error {
        CompleteTwoFactorError::SessionExpired => {
            unauthorized(error, CompleteTwoFactorError::SESSION_EXPIRED_CODE)
        }
        CompleteTwoFactorError::CredentialsChanged => {
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(INVALID_CREDENTIALS)
        }
        CompleteTwoFactorError::CodeInvalid => {
            unauthorized(error, CompleteTwoFactorError::CODE_INVALID_CODE)
        }
        CompleteTwoFactorError::Locked { .. } => Problem::new(StatusCode::LOCKED)
            .with_detail(error.to_string())
            .with_code(CompleteTwoFactorError::LOCKED_CODE),
        CompleteTwoFactorError::Unavailable { .. } => {
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE)
        }
        CompleteTwoFactorError::Failed(_) => Problem::internal(error),
    };
    let wait = if let CompleteTwoFactorError::Locked { retry_after }
    | CompleteTwoFactorError::Unavailable { retry_after } = error
    {
        Some(*retry_after)
    } else {
        None
    };
    CompleteRejection(problem, wait)
}

#[cfg(test)]
mod tests;
