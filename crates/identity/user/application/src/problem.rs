//! The problem documents of the user reads, shared by the REST and the GraphQL adapter.

pub mod sign_in;

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;

use crate::error::UserReadError;

/// The detail of the 403 document, as the access-control layer words it.
pub const ACCESS_DENIED: &str = "Access Denied.";

/// The 403 problem of a caller who may not read the record.
#[must_use]
pub fn access_denied() -> Problem {
    Problem::new(StatusCode::FORBIDDEN).with_detail(ACCESS_DENIED)
}

/// The problem of a failed read: 404, 403, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_read(error: BusError<UserReadError>) -> Problem {
    match error {
        BusError::Handler(UserReadError::NotFound) => Problem::not_found(),
        BusError::Handler(UserReadError::Forbidden) => access_denied(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(UserReadError::Unavailable(_))) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
