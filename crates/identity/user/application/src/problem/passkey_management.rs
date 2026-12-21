//! The problem documents of the list and the removal of passkeys.

use axum::http::StatusCode;
use shared_application::http::Problem;

use super::access_denied;
use super::passkey_registration::{AUTHENTICATION_REQUIRED, PasskeyRegistrationRejection};
use super::social_identity::{LAST_SIGN_IN_METHOD_CODE, LAST_SIGN_IN_METHOD_TEMPLATE};
use super::update_user::of_step_up;
use crate::command::passkey_management::{PasskeyManagementError, PasskeyManagementFailure};

/// The rejection of a failed list or removal.
///
/// 401, 403 (also for a sign-in that is not recent or a missing second-factor code), 404 for a passkey that the caller does not have, 409 for the last
/// way to sign in, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_passkey_management(error: PasskeyManagementError) -> PasskeyRegistrationRejection {
    let problem = match error {
        PasskeyManagementError::Forbidden => access_denied(),
        PasskeyManagementError::Unauthenticated => {
            Problem::new(StatusCode::UNAUTHORIZED).with_detail(AUTHENTICATION_REQUIRED)
        }
        PasskeyManagementError::NotFound => Problem::not_found(),
        PasskeyManagementError::LastSignInMethod => Problem::translated(
            StatusCode::CONFLICT,
            LAST_SIGN_IN_METHOD_TEMPLATE,
            Vec::new(),
        )
        .with_code(LAST_SIGN_IN_METHOD_CODE),
        PasskeyManagementError::StepUp(refused) => of_step_up(&refused),
        failure @ PasskeyManagementError::Failed(
            PasskeyManagementFailure::Users(_)
            | PasskeyManagementFailure::Store(_)
            | PasskeyManagementFailure::Identities(_)
            | PasskeyManagementFailure::Events(_),
        ) => Problem::internal(&failure),
    };
    problem.into()
}

#[cfg(test)]
mod tests;
