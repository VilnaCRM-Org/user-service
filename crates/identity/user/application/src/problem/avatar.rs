//! The problem documents of the avatar operations, shared by the REST and the GraphQL adapter.

use axum::http::StatusCode;
use shared_application::http::Problem;
use shared_domain::port::storage::StorageError;
use shared_domain::{Arg, BusError};

use crate::command::remove_avatar::RemoveAvatarError;
use crate::command::upload_avatar::UploadAvatarError;
use crate::problem::access_denied;
use crate::query::serve_avatar::ServeAvatarError;

/// The `extensions.code` of a refused upload.
pub const INVALID_AVATAR_CODE: &str = "INVALID_AVATAR";
/// The catalogue entry of a refused upload: `Invalid avatar: {reason}`.
pub const INVALID_AVATAR_TEMPLATE: &str = "error.invalid-avatar";
/// The detail of the 404 of a key with no object.
pub const AVATAR_NOT_FOUND: &str = "Avatar not found.";
/// The detail of the 503 of an unavailable store on a read.
pub const STORAGE_UNAVAILABLE: &str = "Avatar storage is temporarily unavailable.";
/// The detail of the 503 of a failed write.
pub const NOT_STORED: &str = "The avatar could not be stored.";
/// The detail of the 503 of an image that could not be encoded.
pub const NOT_ENCODED: &str = "The image could not be encoded.";

/// The 503 problem of a failed store, whose cause is logged once.
fn unavailable(failure: &StorageError, detail: &'static str) -> Problem {
    tracing::warn!(error = %failure, "The avatar storage failed");
    Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(detail)
}

/// The problem of a failed upload.
#[must_use]
pub fn of_upload(error: BusError<UploadAvatarError>) -> Problem {
    match error {
        BusError::Handler(UploadAvatarError::NotFound) => Problem::not_found(),
        BusError::Handler(UploadAvatarError::Forbidden) => access_denied(),
        BusError::Handler(UploadAvatarError::Invalid(invalid)) => Problem::translated(
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_AVATAR_TEMPLATE,
            vec![("reason", Arg::Text(invalid.to_string()))],
        )
        .with_code(INVALID_AVATAR_CODE),
        BusError::Handler(UploadAvatarError::EncodingFailed) => {
            Problem::new(StatusCode::SERVICE_UNAVAILABLE).with_detail(NOT_ENCODED)
        }
        BusError::Handler(UploadAvatarError::Storage(failure)) => unavailable(&failure, NOT_STORED),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(UploadAvatarError::Users(_))) => Problem::internal(&failure),
    }
}

/// The problem of a failed removal.
#[must_use]
pub fn of_remove(error: BusError<RemoveAvatarError>) -> Problem {
    match error {
        BusError::Handler(RemoveAvatarError::NotFound) => Problem::not_found(),
        BusError::Handler(RemoveAvatarError::Forbidden) => access_denied(),
        failure @ (BusError::NotRegistered { .. }
        | BusError::Handler(RemoveAvatarError::Users(_))) => Problem::internal(&failure),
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
