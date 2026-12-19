//! The problem document of a failed request for a password reset, shared by the REST and the
//! GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;

use crate::command::request_password_reset::RequestPasswordResetError;

/// The problem of a failed request.
///
/// An address that asked too often gets the 429 with the translated message and the code
/// `PASSWORD_RESET_RATE_LIMITED`; any other failure is the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_request_password_reset(error: BusError<RequestPasswordResetError>) -> Problem {
    match error {
        BusError::Handler(RequestPasswordResetError::RateLimited) => Problem::translated(
            StatusCode::TOO_MANY_REQUESTS,
            RequestPasswordResetError::RATE_LIMITED_TEMPLATE,
            Vec::new(),
        )
        .with_code(RequestPasswordResetError::RATE_LIMITED_CODE),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            RequestPasswordResetError::Limiter(_)
            | RequestPasswordResetError::Users(_)
            | RequestPasswordResetError::Event(_)
            | RequestPasswordResetError::Store(_),
        )) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
