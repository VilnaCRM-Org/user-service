//! The problem documents of the profile update, shared by the REST and the GraphQL adapter.

use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use shared_application::http::Problem;
use shared_domain::BusError;

use super::{access_denied, hasher_busy};
use crate::command::sign_in::HASHER_BUSY_RETRY_AFTER;
use crate::command::two_factor::TwoFactorError;
use crate::command::update_user::UpdateUserError;
use crate::problem::sign_in::{ACCOUNT_LOCKED, TEMPORARILY_UNAVAILABLE, retry_after_seconds};
use crate::problem::signup_mail_limit;
use crate::step_up::StepUpError;

/// The challenge of a 401: the access token is a bearer token.
const BEARER: &str = "Bearer";

/// A failed update: its problem, which answers 401 with the `Bearer` challenge where PHP did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRejection(Box<Problem>, Option<Duration>);

impl From<Problem> for UpdateRejection {
    fn from(problem: Problem) -> Self {
        Self(Box::new(problem), None)
    }
}

impl UpdateRejection {
    /// The problem document, for the GraphQL adapter, which has no headers.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        *self.0
    }
}

impl IntoResponse for UpdateRejection {
    fn into_response(self) -> Response {
        let challenge = self.0.status == StatusCode::UNAUTHORIZED.as_u16();
        let wait = self.1;
        let mut response = (*self.0).into_response();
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
        StepUpError::Unavailable { .. } => {
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE)
        }
        StepUpError::Failed(_) => Problem::internal(error),
    }
}

/// The rejection of a refused step-up check, with the `Retry-After` of a busy hasher.
pub(crate) fn rejection_of_step_up(error: &StepUpError) -> UpdateRejection {
    UpdateRejection(Box::new(of_step_up(error)), step_up_wait(error))
}

/// How long a refused step-up check asks the client to wait, when it does.
const fn step_up_wait(error: &StepUpError) -> Option<Duration> {
    if let StepUpError::Unavailable { retry_after } = error {
        Some(*retry_after)
    } else {
        None
    }
}

/// The rejection of a failed update.
///
/// 404, 403, 401, 400 for a wrong current password, 423 while wrong current passwords lock the
/// account, 503 while the lockout cannot be checked, 429 when the mails of an address change are over a
/// daily limit, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_update(error: BusError<UpdateUserError>) -> UpdateRejection {
    let mut wait = None;
    let problem = match error {
        BusError::Handler(UpdateUserError::NotFound) => Problem::not_found(),
        BusError::Handler(UpdateUserError::Forbidden) => access_denied(),
        BusError::Handler(UpdateUserError::InvalidPassword) => Problem::translated(
            StatusCode::BAD_REQUEST,
            UpdateUserError::INVALID_PASSWORD_TEMPLATE,
            Vec::new(),
        )
        .with_code(UpdateUserError::INVALID_PASSWORD_CODE),
        BusError::Handler(UpdateUserError::Locked { retry_after }) => {
            wait = Some(retry_after);
            Problem::new(StatusCode::LOCKED).with_detail(ACCOUNT_LOCKED)
        }
        BusError::Handler(UpdateUserError::Unavailable { retry_after }) => {
            wait = Some(retry_after);
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(TEMPORARILY_UNAVAILABLE)
        }
        BusError::Handler(UpdateUserError::StepUp(refused)) => {
            wait = step_up_wait(&refused);
            of_step_up(&refused)
        }
        BusError::Handler(UpdateUserError::Hashing(ref cause)) if cause.is_busy() => {
            wait = Some(HASHER_BUSY_RETRY_AFTER);
            hasher_busy()
        }
        BusError::Handler(UpdateUserError::MailLimit(reached)) => signup_mail_limit(reached),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            UpdateUserError::Hashing(_) | UpdateUserError::Users(_) | UpdateUserError::Store(_),
        )) => Problem::internal(&failure),
    };
    UpdateRejection(Box::new(problem), wait)
}

#[cfg(test)]
mod tests;
