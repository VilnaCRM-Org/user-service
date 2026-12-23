//! The problem documents of the avatar operations, shared by the REST and the GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::port::storage::StorageError;
use shared_domain::{Arg, BusError};

use crate::command::remove_avatar::RemoveAvatarError;
use crate::command::upload_avatar::UploadAvatarError;
use crate::problem::access_denied;
use crate::problem::sign_out::AUTHENTICATION_REQUIRED;
use crate::query::serve_avatar::ServeAvatarError;

/// The `extensions.code` of a refused upload.
pub const INVALID_AVATAR_CODE: &str = "INVALID_AVATAR";
/// The catalogue entry of a refused upload: `Invalid avatar: {reason}`.
pub const INVALID_AVATAR_TEMPLATE: &str = "error.invalid-avatar";
/// The detail of the 404 of a key with no object.
pub const AVATAR_NOT_FOUND: &str = "Avatar not found.";
/// The detail of the 503 of an unavailable store on a read.
pub const STORAGE_UNAVAILABLE: &str = "Avatar storage is temporarily unavailable.";

// A failed write or an image that cannot be encoded is a 503 without detail: PHP maps the
// `AvatarStorageException` to 503 through API Platform, which keeps the message of a server error
// out of the body outside debug mode. Only the read of an avatar words its 503 itself.

/// The 503 problem of a failed read of the store, whose cause is logged once.
fn unavailable(failure: &StorageError, detail: &'static str) -> Problem {
    tracing::warn!(error = %failure, "The avatar storage failed");
    Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(detail)
}

/// The 401 of a session that ended while the request was on its way.
fn signed_out() -> Problem {
    Problem::new(StatusCode::UNAUTHORIZED).with_detail(AUTHENTICATION_REQUIRED)
}

/// The problem of a failed upload.
#[must_use]
pub fn of_upload(error: BusError<UploadAvatarError>) -> Problem {
    match error {
        BusError::Handler(UploadAvatarError::NotFound) => Problem::not_found(),
        BusError::Handler(UploadAvatarError::Forbidden) => access_denied(),
        BusError::Handler(UploadAvatarError::Unauthenticated) => signed_out(),
        BusError::Handler(UploadAvatarError::Invalid(invalid)) => Problem::translated(
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_AVATAR_TEMPLATE,
            vec![("reason", Arg::Text(invalid.to_string()))],
        )
        .with_code(INVALID_AVATAR_CODE),
        BusError::Handler(UploadAvatarError::EncodingFailed) => {
            Problem::new(StatusCode::SERVICE_UNAVAILABLE)
        }
        BusError::Handler(UploadAvatarError::Storage(failure)) => Problem::from(failure),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            UploadAvatarError::Users(_) | UploadAvatarError::Sessions(_),
        )) => Problem::internal(&failure),
    }
}

/// The problem of a failed removal.
#[must_use]
pub fn of_remove(error: BusError<RemoveAvatarError>) -> Problem {
    match error {
        BusError::Handler(RemoveAvatarError::NotFound) => Problem::not_found(),
        BusError::Handler(RemoveAvatarError::Forbidden) => access_denied(),
        BusError::Handler(RemoveAvatarError::Unauthenticated) => signed_out(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(
            RemoveAvatarError::Users(_) | RemoveAvatarError::Sessions(_),
        )) => Problem::internal(&failure),
    }
}

/// The problem of a failed read of an avatar.
#[must_use]
pub fn of_serve(error: BusError<ServeAvatarError>) -> Problem {
    match error {
        BusError::Handler(ServeAvatarError::NotFound) => {
            Problem::new(StatusCode::NOT_FOUND).with_detail(AVATAR_NOT_FOUND)
        }
        BusError::Handler(ServeAvatarError::Unavailable(failure)) => {
            unavailable(&failure, STORAGE_UNAVAILABLE)
        }
        failure @ BusError::NotRegistered { .. } => Problem::internal(&failure),
    }
}

#[cfg(test)]
mod tests;
