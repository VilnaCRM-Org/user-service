//! The problem documents of a failed token refresh, shared by the REST and the GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;

use super::sign_in::SignInRejection;
use crate::command::refresh_token::RefreshError;

/// The detail of the 401 document.
pub const INVALID_REFRESH_TOKEN: &str = "Invalid refresh token.";

/// The rejection of a failed refresh: 401 with the bearer challenge, or the 500 problem, whose
/// cause is logged once and which names no storage detail.
#[must_use]
pub fn of_refresh(error: RefreshError) -> SignInRejection {
    let problem = match error {
        RefreshError::Invalid => {
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(INVALID_REFRESH_TOKEN)
        }
        failure @ RefreshError::Failed(_) => Problem::internal(&failure),
    };
    SignInRejection::new(problem, None)
}

#[cfg(test)]
mod tests;
