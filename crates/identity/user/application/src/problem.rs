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
use shared_application::http::problem::Violation;
use shared_domain::BusError;

use user_domain::confirmation::SignupMailLimitReached;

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

/// The error code of a token that lacks the scope an operation needs (RFC 6750, section 3.1).
pub const INSUFFICIENT_SCOPE: &str = "insufficient_scope";

/// The 403 answer to a service token without the scope `users:create`: the problem document
/// (`code` `insufficient_scope`) and the `WWW-Authenticate` challenge that names the scope.
#[must_use]
pub fn insufficient_scope_users_create() -> axum::response::Response {
    use axum::http::HeaderValue;
    use axum::http::header::WWW_AUTHENTICATE;
    use axum::response::IntoResponse as _;

    let mut response = Problem::new(StatusCode::FORBIDDEN)
        .with_detail("The access token lacks the \"users:create\" scope this operation needs.")
        .with_code(INSUFFICIENT_SCOPE)
        .into_response();
    response.headers_mut().insert(
        WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer error=\"insufficient_scope\", scope=\"users:create\""),
    );
    response
}

/// The problem of a hash that was refused as busy, by the queue of the hashes or by the cap of the
/// client: the unavailable answer of the lockout, which the client may try again.
pub(crate) fn hasher_busy() -> Problem {
    Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(sign_in::TEMPORARILY_UNAVAILABLE)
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

/// The 429 problem of a day whose confirmation mails are used up, for everyone or for one address,
/// with the wait until the next day.
#[must_use]
pub fn signup_mail_limit(reached: SignupMailLimitReached) -> Problem {
    Problem::translated(
        StatusCode::TOO_MANY_REQUESTS,
        reached.translation_template(),
        Vec::new(),
    )
    .with_public_code(reached.code())
    .with_retry_after(reached.retry_after)
}

/// The 422 problem of a version of the privacy text that the service does not know.
fn unknown_privacy_version() -> Problem {
    Problem::validation_failed(vec![Violation {
        property_path: "acceptedPrivacyVersion".to_owned(),
        message: CreateUserError::UNKNOWN_PRIVACY_VERSION_TEMPLATE.to_owned(),
        code: Some(CreateUserError::UNKNOWN_PRIVACY_VERSION_CODE.to_owned()),
    }])
}

/// The problem of a failed registration.
///
/// It is the 409 of an address that another account took while the registration ran, the 422 of an
/// unknown version of the privacy text, the 429 of a day whose sign-up mails are used up, or the
/// 500 problem, whose cause is logged once.
#[must_use]
pub fn of_create(error: BusError<CreateUserError>) -> Problem {
    match error {
        BusError::Handler(CreateUserError::DuplicateEmail { .. }) => Problem::translated(
            StatusCode::CONFLICT,
            CreateUserError::DUPLICATE_EMAIL_TEMPLATE,
            Vec::new(),
        )
        .with_code(CreateUserError::DUPLICATE_EMAIL_CODE),
        BusError::Handler(CreateUserError::UnknownPrivacyVersion) => unknown_privacy_version(),
        BusError::Handler(CreateUserError::MailLimit(reached)) => signup_mail_limit(reached),
        BusError::Handler(CreateUserError::Hashing(ref cause)) if cause.is_busy() => hasher_busy(),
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
