//! The problem documents of a failed social flow (`OAuthExceptionListener`).
//!
//! The documents carry the stable `error_code` besides the usual members, and a static `detail`
//! that never holds what a provider said.

use std::time::Duration;

use axum::Json;
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde_json::json;
use shared_application::http::Problem;
use user_domain::social::{SocialFlowError, SocialIdentityError};

use crate::command::sign_in::HASHER_BUSY_RETRY_AFTER;
use crate::command::social_sign_in::SocialSignInError;
use crate::http::social_link::problem::of_link;
use crate::problem::sign_in::{ACCOUNT_LOCKED, TEMPORARILY_UNAVAILABLE};

const CONTENT_TYPE_PROBLEM: &str = "application/problem+json";

/// A problem document with its `error_code`.
pub(crate) fn document(status: u16, detail: &str, error_code: &str) -> Response {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = json!({
        "type": format!("/errors/{status}"),
        "title": "An error occurred",
        "detail": detail,
        "status": status,
        "error_code": error_code,
    });
    let mut response = (code, Json(body)).into_response();
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_PROBLEM));
    response
}

/// The whole seconds of `wait`, rounded up and never zero.
fn seconds(wait: Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
        .max(1)
}

/// The answer to a flow that stopped.
#[must_use]
pub fn of_flow(error: SocialFlowError) -> Response {
    let mut response = document(error.status(), error.detail(), error.code());
    if let SocialFlowError::StateStoreUnavailable { retry_after } = error {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from(seconds(retry_after)));
    }
    response
}

/// A problem that asks the client to wait `retry_after`.
fn wait(status: u16, detail: &str, error_code: &str, retry_after: Duration) -> Response {
    let mut response = document(status, detail, error_code);
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(seconds(retry_after)));
    response
}

/// The answer to a link that the store refused.
fn of_identity(error: SocialIdentityError) -> Response {
    match error {
        SocialIdentityError::ProviderAlreadyLinked => document(
            409,
            "This provider is already linked to your account.",
            "provider_already_linked",
        ),
        SocialIdentityError::ProviderAccountAlreadyLinked => document(
            409,
            "This provider account is already linked to another user.",
            "provider_account_already_linked",
        ),
        failure @ (SocialIdentityError::Unlinked
        | SocialIdentityError::NotFound
        | SocialIdentityError::Unavailable) => {
            Problem::internal(&SocialSignInError::Identity(failure)).into_response()
        }
    }
}

/// The answer to a failed social sign-in.
#[must_use]
pub fn of_social(error: SocialSignInError) -> Response {
    match error {
        SocialSignInError::Flow(flow) => of_flow(flow),
        SocialSignInError::UnconfirmedAccountLink => document(
            409,
            "An unconfirmed account has this email. Confirm it and reset the password.",
            "unconfirmed_account_link",
        ),
        SocialSignInError::DuplicateEmail => document(
            409,
            "Email address matches multiple local users; automatic linking is blocked.",
            "duplicate_email",
        ),
        // The published 409 codes are a closed list; this one says that linking is blocked.
        SocialSignInError::LinkRefused => document(
            409,
            "The account of this email address changed; automatic linking is blocked.",
            "duplicate_email",
        ),
        SocialSignInError::AccountChanged => document(
            400,
            "The account changed during the sign-in. Sign in again.",
            "account_changed",
        ),
        SocialSignInError::SocialIdentityUnlinked => document(
            409,
            "This provider account was unlinked. Sign in another way to link it again.",
            "social_identity_unlinked",
        ),
        SocialSignInError::Identity(error) => of_identity(error),
        SocialSignInError::Locked { retry_after } => {
            wait(423, ACCOUNT_LOCKED, "account_locked", retry_after)
        }
        SocialSignInError::LockoutUnavailable { retry_after } => wait(
            503,
            TEMPORARILY_UNAVAILABLE,
            "temporarily_unavailable",
            retry_after,
        ),
        SocialSignInError::Link(link) => of_link(link),
        SocialSignInError::UserNotFound => Problem::not_found().into_response(),
        SocialSignInError::Hashing(ref cause) if cause.is_busy() => wait(
            503,
            TEMPORARILY_UNAVAILABLE,
            "temporarily_unavailable",
            HASHER_BUSY_RETRY_AFTER,
        ),
        failure @ (SocialSignInError::Users(_)
        | SocialSignInError::Hashing(_)
        | SocialSignInError::Session(_)) => Problem::internal(&failure).into_response(),
    }
}

#[cfg(test)]
mod tests;
