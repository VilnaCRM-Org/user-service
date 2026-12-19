//! The problem documents of the two-factor use cases, shared by the REST and the GraphQL adapter.

use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;

use crate::command::two_factor::TwoFactorError;

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed two-factor use case: its problem, which answers 401 with the `Bearer` challenge where
/// PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoFactorRejection(Problem);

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
        let mut response = self.0.into_response();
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

/// The rejection of a failed use case: 401, 403, 409, or the 500 problem, whose cause is logged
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
        TwoFactorError::Failed(_) => Problem::internal(error),
    };
    TwoFactorRejection(problem)
}

#[cfg(test)]
mod tests;
