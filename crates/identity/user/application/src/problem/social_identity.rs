//! The problem documents of the unlink of a provider and of the reads of the linked providers, for
//! the GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::BusError;
use user_domain::social::SocialIdentityError;

use super::access_denied;
use super::update_user::of_step_up;
use crate::command::social_unlink::SocialUnlinkError;
use crate::http::social_link::problem::SESSION_MISSING;
use crate::query::social_identities::SocialIdentitiesError;

/// The code of the refusal to remove the last way to sign in.
pub const LAST_SIGN_IN_METHOD_CODE: &str = "LAST_SIGN_IN_METHOD";
/// The message of the refusal to remove the last way to sign in.
pub const LAST_SIGN_IN_METHOD_TEMPLATE: &str = "error.last-sign-in-method";

/// The problem of a failed unlink.
///
/// 409 for the last way to sign in, 404 for a provider that is not
/// linked or a user that is gone, the step-up problems, 401 for a token without a session, or the
/// 500 problem, whose cause is logged once.
#[must_use]
pub fn of_unlink(error: BusError<SocialUnlinkError>) -> Problem {
    match error {
        BusError::Handler(SocialUnlinkError::SessionMissing) => {
            Problem::blank(StatusCode::UNAUTHORIZED).with_detail(SESSION_MISSING)
        }
        BusError::Handler(SocialUnlinkError::UserNotFound) => Problem::not_found(),
        BusError::Handler(SocialUnlinkError::NotLinked) => Problem::translated(
            StatusCode::NOT_FOUND,
            SocialIdentityError::NotFound.translation_template(),
            Vec::new(),
        )
        .with_code(SocialIdentityError::NotFound.code()),
        BusError::Handler(SocialUnlinkError::LastSignInMethod) => Problem::translated(
            StatusCode::CONFLICT,
            LAST_SIGN_IN_METHOD_TEMPLATE,
            Vec::new(),
        )
        .with_code(LAST_SIGN_IN_METHOD_CODE),
        BusError::Handler(SocialUnlinkError::StepUp(refused)) => of_step_up(&refused),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            SocialUnlinkError::Identity(_)
            | SocialUnlinkError::Users(_)
            | SocialUnlinkError::Passkeys(_)
            | SocialUnlinkError::Events(_),
        )) => Problem::internal(&failure),
    }
}

/// The problem of a failed read of the linked providers: "Access Denied." for a caller that is not
/// a user, or the 500 problem, whose cause is logged once.
#[must_use]
pub fn of_identities(error: BusError<SocialIdentitiesError>) -> Problem {
    match error {
        BusError::Handler(SocialIdentitiesError::Forbidden) => access_denied(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(SocialIdentitiesError::Unavailable(_))) => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
