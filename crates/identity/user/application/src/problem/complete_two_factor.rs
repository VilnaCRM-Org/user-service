//! The problem documents of a failed completion of a sign-in, shared by the REST and the GraphQL
//! adapter.

use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::complete_two_factor::CompleteTwoFactorError;

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed completion: its problem, which answers 401 with the `Bearer` challenge where PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteRejection(Problem);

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
        let mut response = self.0.into_response();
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

/// The rejection of a failed completion: 401 for a step or a code that is not valid, or the 500
/// problem, whose cause is logged once.
#[must_use]
pub fn of_complete(error: &CompleteTwoFactorError) -> CompleteRejection {
    let problem = match error {
        CompleteTwoFactorError::SessionExpired => {
            unauthorized(error, CompleteTwoFactorError::SESSION_EXPIRED_CODE)
        }
        CompleteTwoFactorError::CodeInvalid => {
            unauthorized(error, CompleteTwoFactorError::CODE_INVALID_CODE)
        }
        CompleteTwoFactorError::Failed(_) => Problem::internal(error),
    };
    CompleteRejection(problem)
}

#[cfg(test)]
mod tests;
