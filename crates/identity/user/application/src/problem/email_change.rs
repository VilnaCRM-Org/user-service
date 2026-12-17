//! The problem documents of the e-mail change tokens, shared by the two mutations.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;

use crate::command::email_change::EmailChangeTokenError;

/// The detail of the 409 of a request that a newer one replaced.
pub const SUPERSEDED_DETAIL: &str = "The e-mail change request was superseded.";

/// The problem of a failed settlement.
///
/// It is the 404 for a token that no request holds, 400 for an expired
/// one, 409 for an address that another account owns and for a superseded request, or the 500
/// problem, whose cause is logged once.
#[must_use]
pub fn of_email_change(error: BusError<EmailChangeTokenError>) -> Problem {
    match error {
        BusError::Handler(EmailChangeTokenError::TokenNotFound) => Problem::translated(
            StatusCode::NOT_FOUND,
            EmailChangeTokenError::TOKEN_NOT_FOUND_TEMPLATE,
            Vec::new(),
        )
        .with_code(EmailChangeTokenError::TOKEN_NOT_FOUND_CODE),
        BusError::Handler(EmailChangeTokenError::TokenExpired) => Problem::translated(
            StatusCode::BAD_REQUEST,
            EmailChangeTokenError::TOKEN_EXPIRED_TEMPLATE,
            Vec::new(),
        )
        .with_code(EmailChangeTokenError::TOKEN_EXPIRED_CODE),
        BusError::Handler(EmailChangeTokenError::DuplicateEmail) => Problem::translated(
            StatusCode::CONFLICT,
            EmailChangeTokenError::DUPLICATE_EMAIL_TEMPLATE,
            Vec::new(),
        )
        .with_code(EmailChangeTokenError::DUPLICATE_EMAIL_CODE),
        BusError::Handler(EmailChangeTokenError::Superseded) => Problem::new(StatusCode::CONFLICT)
            .with_detail(SUPERSEDED_DETAIL)
            .with_code(EmailChangeTokenError::SUPERSEDED_CODE),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(EmailChangeTokenError::Store(_))) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
