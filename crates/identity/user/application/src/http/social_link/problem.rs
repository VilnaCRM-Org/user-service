//! The problem documents of a failed link start and of a link flow that failed without a result
//! code.

use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use shared_application::http::Problem;

use crate::command::social_link::SocialLinkError;
use crate::command::social_sign_in::SocialSignInError;
use crate::http::social_sign_in::problem::{document, of_social};
use crate::problem::update_user::{UpdateRejection, of_step_up};

/// The detail of the 401 of a token without a session.
pub const SESSION_MISSING: &str = "Session ID not found in token.";

/// The answer to a link that failed.
///
/// The refusals of the step-up are worded as the PHP controller words them,
/// the problems of the flow and of the links, the 404 of a user that is gone, or the 500 problem,
/// whose cause is logged once.
#[must_use]
pub fn of_link(error: SocialLinkError) -> Response {
    match error {
        SocialLinkError::SessionMissing => UpdateRejection::from(
            Problem::blank(StatusCode::UNAUTHORIZED).with_detail(SESSION_MISSING),
        )
        .into_response(),
        SocialLinkError::UserNotFound => Problem::not_found().into_response(),
        SocialLinkError::AccountUnconfirmed => document(
            403,
            "Confirm your e-mail address before you link a provider account.",
            "account_unconfirmed",
        ),
        SocialLinkError::StepUp(refused) => {
            UpdateRejection::from(of_step_up(&refused)).into_response()
        }
        SocialLinkError::Flow(flow) => of_social(SocialSignInError::Flow(flow)),
        SocialLinkError::Identity(identity) => of_social(SocialSignInError::Identity(identity)),
        failure @ (SocialLinkError::SessionEnded
        | SocialLinkError::Users(_)
        | SocialLinkError::Sessions(_)
        | SocialLinkError::Events(_)) => Problem::internal(&failure).into_response(),
    }
}

#[cfg(test)]
mod tests;
