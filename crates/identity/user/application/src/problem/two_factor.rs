//! The problem documents of the two-factor use cases, shared by the REST and the GraphQL adapter.

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::two_factor::TwoFactorError;
use crate::problem::sign_in::{TEMPORARILY_UNAVAILABLE, retry_after_seconds};

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed two-factor use case: its problem, which answers 401 with the `Bearer` challenge where
/// PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoFactorRejection(Problem, Option<Duration>);

impl TwoFactorRejection {
    /// The problem document, for the GraphQL adapter, which has no headers.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        self.0
    }
}

impl IntoResponse for TwoFactorRejection {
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

fn plain(status: StatusCode, error: &TwoFactorError, code: &'static str) -> Problem {
    Problem::new(status)
        .with_detail(error.to_string())
        .with_code(code)
}

/// The rejection of a failed use case: 401, 403, 409, 423, 503 or the 500 problem, whose cause is logged
/// once.
#[must_use]
pub fn of_two_factor(error: &TwoFactorError) -> TwoFactorRejection {
    let problem = match error {
        TwoFactorError::AuthenticationRequired => {
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(error.to_string())
        }
        TwoFactorError::AccessDenied => {
            Problem::new(StatusCode::FORBIDDEN).with_detail(error.to_string())
        }
        TwoFactorError::AccountUnconfirmed => plain(
            StatusCode::FORBIDDEN,
            error,
            TwoFactorError::ACCOUNT_UNCONFIRMED_CODE,
        ),
        TwoFactorError::AlreadyEnabled => plain(
            StatusCode::CONFLICT,
            error,
            TwoFactorError::ALREADY_ENABLED_CODE,
        ),
        TwoFactorError::NotEnabled => plain(
            StatusCode::FORBIDDEN,
            error,
            TwoFactorError::NOT_ENABLED_CODE,
        ),
        TwoFactorError::SetupNotInitiated => plain(
            StatusCode::UNAUTHORIZED,
            error,
            TwoFactorError::SETUP_NOT_INITIATED_CODE,
        ),
        TwoFactorError::CodeInvalid => plain(
            StatusCode::UNAUTHORIZED,
            error,
            TwoFactorError::CODE_INVALID_CODE,
        ),
        TwoFactorError::ReauthenticationRequired => plain(
            StatusCode::FORBIDDEN,
            error,
            TwoFactorError::REAUTHENTICATION_REQUIRED_CODE,
        ),
        TwoFactorError::TooManyAttempts { .. } => plain(
            StatusCode::LOCKED,
            error,
            TwoFactorError::TOO_MANY_ATTEMPTS_CODE,
        ),
        TwoFactorError::Unavailable { .. } => {
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE)
        }
        TwoFactorError::Failed(_) => Problem::internal(error),
    };
    let wait = if let TwoFactorError::TooManyAttempts { retry_after }
    | TwoFactorError::Unavailable { retry_after } = error
    {
        Some(*retry_after)
    } else {
        None
    };
    TwoFactorRejection(problem, wait)
}

#[cfg(test)]
mod tests;
