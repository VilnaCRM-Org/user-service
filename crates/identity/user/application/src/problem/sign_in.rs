//! The problem documents of a failed sign-in, shared by the REST and the GraphQL adapter.

use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::sign_in::SignInError;

/// The detail of the 401 document.
pub const INVALID_CREDENTIALS: &str = "Invalid credentials.";
/// The detail of the 423 document.
pub const ACCOUNT_LOCKED: &str = "Account temporarily locked";
/// The detail of the 503 document of an unavailable lockout store.
pub const TEMPORARILY_UNAVAILABLE: &str =
    "The service is temporarily unavailable. Please try again later.";

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed sign-in: its problem and the headers that go with the status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInRejection {
    problem: Problem,
    retry_after: Option<Duration>,
}

impl SignInRejection {
    /// A rejection that answers `problem` and, when given, asks the client to wait `retry_after`.
    #[must_use]
    pub const fn new(problem: Problem, retry_after: Option<Duration>) -> Self {
        Self {
            problem,
            retry_after,
        }
    }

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

    /// The wait that the client is asked to keep, if any.
    #[must_use]
    pub const fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }
}

/// The whole seconds of `wait`, rounded up and never zero: the value of a `Retry-After` header.
#[must_use]
pub fn retry_after_seconds(wait: Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
        .max(1)
}

impl IntoResponse for SignInRejection {
    fn into_response(self) -> Response {
        let challenge = self.problem.status == StatusCode::UNAUTHORIZED.as_u16();
        let retry_after = self.retry_after;
        let mut response = self.problem.into_response();
        if let Some(wait) = retry_after {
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

/// The rejection of a failed sign-in: 401, 423, 503, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_sign_in(error: SignInError) -> SignInRejection {
    let (problem, retry_after) = match error {
        SignInError::InvalidCredentials => (
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(INVALID_CREDENTIALS),
            None,
        ),
        SignInError::Locked { retry_after } => (
            Problem::new(StatusCode::LOCKED).with_detail(ACCOUNT_LOCKED),
            Some(retry_after),
        ),
        SignInError::Unavailable { retry_after } => (
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE),
            Some(retry_after),
        ),
        failure @ SignInError::Failed(_) => (Problem::internal(&failure), None),
    };
    SignInRejection::new(problem, retry_after)
}

#[cfg(test)]
mod tests;
