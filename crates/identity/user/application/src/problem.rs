//! The problem documents of the user reads, shared by the REST and the GraphQL adapter.

pub mod avatar;
pub mod complete_two_factor;
pub mod confirm_password_reset;
pub mod email_change;
pub mod passkey_management;
pub mod passkey_registration;
pub mod passkey_sign_in;
pub mod passkey_sign_up;
pub mod refresh_token;
pub mod request_password_reset;
pub mod sign_in;
pub mod sign_out;
pub mod social_identity;
pub mod two_factor;
pub mod update_user;

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;

use crate::command::create_user::CreateUserError;
use crate::command::delete_user::UserDeletionError;
use crate::error::UserReadError;
use update_user::of_step_up;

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

/// The problem of a failed registration: the 409 of an address that another account took while the
/// registration ran, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_create(error: BusError<CreateUserError>) -> Problem {
    match error {
        BusError::Handler(CreateUserError::DuplicateEmail { .. }) => Problem::translated(
            StatusCode::CONFLICT,
            CreateUserError::DUPLICATE_EMAIL_TEMPLATE,
            Vec::new(),
        )
        .with_code(CreateUserError::DUPLICATE_EMAIL_CODE),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            CreateUserError::Hashing(_) | CreateUserError::Event(_) | CreateUserError::Store(_),
        )) => Problem::internal(&failure),
    }
}

/// The problem of a failed deletion: 404, 403, the step-up problems (403 for a stale sign-in or a
/// missing code, 401 for a wrong code), or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_delete(error: BusError<UserDeletionError>) -> Problem {
    match error {
        BusError::Handler(UserDeletionError::NotFound) => Problem::not_found(),
        BusError::Handler(UserDeletionError::Forbidden) => access_denied(),
        BusError::Handler(UserDeletionError::StepUp(refused)) => of_step_up(&refused),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            UserDeletionError::Unavailable(_)
            | UserDeletionError::Removal(_)
            | UserDeletionError::Event(_),
        )) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
