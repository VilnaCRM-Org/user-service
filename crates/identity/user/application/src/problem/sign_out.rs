//! The problem documents of a failed sign-out, shared by the REST and the GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;

use super::sign_in::SignInRejection;
use crate::command::sign_out::SignOutFailure;

/// The detail of the 401 document.
pub const AUTHENTICATION_REQUIRED: &str = "Authentication required.";

/// The rejection of a failed sign-out: 401 with the bearer challenge, or the 500 problem, whose
/// cause is logged once and which names no storage detail.
#[must_use]
pub fn of_sign_out(error: SignOutFailure) -> SignInRejection {
    let problem = match error {
        SignOutFailure::Unauthenticated => {
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(AUTHENTICATION_REQUIRED)
        }
        failure @ SignOutFailure::Failed(_) => Problem::internal(&failure),
    };
    SignInRejection::new(problem, None)
}

#[cfg(test)]
mod tests;
