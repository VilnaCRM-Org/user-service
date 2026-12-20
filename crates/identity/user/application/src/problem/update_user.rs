//! The problem documents of the profile update, shared by the REST and the GraphQL adapter.

use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;
use shared_domain::BusError;

use super::access_denied;
use crate::command::two_factor::TwoFactorError;
use crate::command::update_user::UpdateUserError;
use crate::step_up::StepUpError;

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed update: its problem, which answers 401 with the `Bearer` challenge where PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRejection(Problem);

impl From<Problem> for UpdateRejection {
    fn from(problem: Problem) -> Self {
        Self(problem)
    }
}

impl UpdateRejection {
    /// The problem document, for the GraphQL adapter, which has no headers.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        self.0
    }
}

impl IntoResponse for UpdateRejection {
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

fn plain(status: StatusCode, error: &StepUpError) -> Problem {
    Problem::new(status).with_detail(error.to_string())
}

/// The problem of a refused step-up check.
pub(crate) fn of_step_up(error: &StepUpError) -> Problem {
    match error {
        StepUpError::ReauthenticationRequired => plain(StatusCode::FORBIDDEN, error)
            .with_code(TwoFactorError::REAUTHENTICATION_REQUIRED_CODE),
        StepUpError::CodeRequired => plain(StatusCode::FORBIDDEN, error),
        StepUpError::CodeInvalid => {
            plain(StatusCode::UNAUTHORIZED, error).with_code(TwoFactorError::CODE_INVALID_CODE)
        }
        StepUpError::TooManyAttempts { .. } => {
            plain(StatusCode::LOCKED, error).with_code(TwoFactorError::TOO_MANY_ATTEMPTS_CODE)
        }
        StepUpError::Failed(_) => Problem::internal(error),
    }
}

/// The rejection of a failed update: 404, 403, 401, 400 for a wrong current password, or the 500
/// problem, whose cause is logged once.
#[must_use]
pub fn of_update(error: BusError<UpdateUserError>) -> UpdateRejection {
    let problem = match error {
        BusError::Handler(UpdateUserError::NotFound) => Problem::not_found(),
        BusError::Handler(UpdateUserError::Forbidden) => access_denied(),
        BusError::Handler(UpdateUserError::InvalidPassword) => Problem::translated(
            StatusCode::BAD_REQUEST,
            UpdateUserError::INVALID_PASSWORD_TEMPLATE,
            Vec::new(),
        )
        .with_code(UpdateUserError::INVALID_PASSWORD_CODE),
        BusError::Handler(UpdateUserError::StepUp(refused)) => of_step_up(&refused),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            UpdateUserError::Hashing(_) | UpdateUserError::Users(_) | UpdateUserError::Store(_),
        )) => Problem::internal(&failure),
    };
    UpdateRejection(problem)
}

#[cfg(test)]
mod tests;
