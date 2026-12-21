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
    use StatusCode as S;
    use TwoFactorError as E;

    // The status of the use cases that answer with the message of the error, and their stable code.
    let (status, code) = match error {
        E::AuthenticationRequired => (S::UNAUTHORIZED, None),
        E::AccessDenied => (S::FORBIDDEN, None),
        E::AccountUnconfirmed => (S::FORBIDDEN, Some(E::ACCOUNT_UNCONFIRMED_CODE)),
        E::AlreadyEnabled => (S::CONFLICT, Some(E::ALREADY_ENABLED_CODE)),
        E::NotEnabled => (S::FORBIDDEN, Some(E::NOT_ENABLED_CODE)),
        E::SetupNotInitiated => (S::UNAUTHORIZED, Some(E::SETUP_NOT_INITIATED_CODE)),
        E::CodeInvalid => (S::UNAUTHORIZED, Some(E::CODE_INVALID_CODE)),
        E::ReauthenticationRequired => (S::FORBIDDEN, Some(E::REAUTHENTICATION_REQUIRED_CODE)),
        E::TooManyAttempts { .. } => (S::LOCKED, Some(E::TOO_MANY_ATTEMPTS_CODE)),
        E::Unavailable { retry_after } => {
            let problem = Problem::new(S::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE);
            return TwoFactorRejection(problem, Some(*retry_after));
        }
        E::Failed(_) => return TwoFactorRejection(Problem::internal(error), None),
    };
    let problem = code.map_or_else(
        || Problem::new(status).with_detail(error.to_string()),
        |code| plain(status, error, code),
    );
    let wait = if let E::TooManyAttempts { retry_after } = error {
        Some(*retry_after)
    } else {
        None
    };
    TwoFactorRejection(problem, wait)
}

#[cfg(test)]
mod tests;
