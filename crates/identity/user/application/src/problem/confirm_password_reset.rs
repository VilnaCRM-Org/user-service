//! The problem document of a failed confirmation of a password reset, shared by the REST and the
//! GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;
use user_domain::password_reset::TokenRefusal;

use crate::command::confirm_password_reset::ConfirmPasswordResetError as Error;
use crate::problem::hasher_busy;

/// The problem of a failed confirmation.
///
/// An unknown token and a missing account are the 404 problems, an expired or used token the 400
/// problems, each with its translated message and its code; any other failure is the 500 problem,
/// whose cause is logged once.
#[must_use]
pub fn of_confirm_password_reset(error: BusError<Error>) -> Problem {
    match error {
        BusError::Handler(Error::Token(TokenRefusal::NotFound)) => Problem::translated(
            StatusCode::NOT_FOUND,
            Error::TOKEN_NOT_FOUND_TEMPLATE,
            Vec::new(),
        )
        .with_code(Error::TOKEN_NOT_FOUND_CODE),
        BusError::Handler(Error::Token(TokenRefusal::Expired)) => Problem::translated(
            StatusCode::BAD_REQUEST,
            Error::TOKEN_EXPIRED_TEMPLATE,
            Vec::new(),
        )
        .with_code(Error::TOKEN_EXPIRED_CODE),
        BusError::Handler(Error::Token(TokenRefusal::AlreadyUsed)) => Problem::translated(
            StatusCode::BAD_REQUEST,
            Error::TOKEN_ALREADY_USED_TEMPLATE,
            Vec::new(),
        )
        .with_code(Error::TOKEN_ALREADY_USED_CODE),
        BusError::Handler(Error::UserNotFound) => Problem::translated(
            StatusCode::NOT_FOUND,
            Error::USER_NOT_FOUND_TEMPLATE,
            Vec::new(),
        )
        .with_code(Error::USER_NOT_FOUND_CODE),
        BusError::Handler(Error::Hashing(ref cause)) if cause.is_busy() => hasher_busy(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            Error::Users(_) | Error::Hashing(_) | Error::Event(_) | Error::Store(_),
        )) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
