//! `POST /api/users/{id}/avatar`.

use std::sync::Arc;

use axum::extract::multipart::{Field, Multipart, MultipartError, MultipartRejection};
use axum::extract::{FromRef, FromRequest as _, Request};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use shared_application::http::{ApiPath, Problem};
use shared_domain::{CommandBus, QueryBus};
use user_domain::avatar::AvatarError;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::command::upload_avatar::UploadAvatar;
use crate::http::caller::Caller;
use crate::http::get_user::document::{Format, UserOutput};
use crate::http::update_user::UpdateBuses;
use crate::problem::avatar::of_upload;
use crate::problem::of_read;
use crate::query::get_user::GetUser;

/// The name of the file part.
pub const FIELD_NAME: &str = "avatar";

/// The detail of the 415 document.
const UNSUPPORTED: &str = "The content type of the request is not supported.";

/// The multipart body of the request, for the documentation.
#[derive(Debug, ToSchema)]
#[expect(
    dead_code,
    reason = "the type only describes the multipart body in the OpenAPI document"
)]
pub struct AvatarUpload {
    /// JPEG, PNG or WebP image, at most 2 MB, at most 4096x4096 pixels.
    #[schema(format = Binary)]
    avatar: String,
}

/// Why the file part could not be read.
enum Failure {
    /// The request has no usable part: the PHP processor answers 422.
    Avatar(AvatarError),
    /// The request is answered as it is: the body is over its limit.
    Problem(Problem),
}

/// The failure of reading the multipart stream: the limit of the body is a 413, anything else
/// means that the part did not arrive.
fn stream_failure(error: &MultipartError, otherwise: AvatarError) -> Failure {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        Failure::Problem(Problem::too_large())
    } else {
        Failure::Avatar(otherwise)
    }
}

/// The bytes of a file part.
async fn contents(field: Field<'_>) -> Result<Vec<u8>, Failure> {
    field
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|error| stream_failure(&error, AvatarError::UploadFailed))
}

/// The first part named `avatar` that is a file, as `files->get('avatar')` finds it.
async fn file_part(mut multipart: Multipart) -> Result<Vec<u8>, Failure> {
    loop {
        match multipart.next_field().await {
            Ok(Some(field)) if field.name() == Some(FIELD_NAME) && field.file_name().is_some() => {
                return contents(field).await;
            }
            Ok(Some(_other)) => {}
            Ok(None) => return Err(Failure::Avatar(AvatarError::MissingPart)),
            Err(error) => return Err(stream_failure(&error, AvatarError::MissingPart)),
        }
    }
}

/// Whether the request declares the media type `multipart/form-data`.
fn is_multipart(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|media| media.trim().eq_ignore_ascii_case("multipart/form-data"))
        })
}

/// The part of the request, or the answer to give instead.
async fn part(
    headers: &HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<Result<Vec<u8>, AvatarError>, Problem> {
    let Ok(multipart) = multipart else {
        // A multipart type without a usable boundary carries no file, which is a missing part.
        return if is_multipart(headers) {
            Ok(Err(AvatarError::MissingPart))
        } else {
            Err(Problem::new(StatusCode::UNSUPPORTED_MEDIA_TYPE).with_detail(UNSUPPORTED))
        };
    };
    match file_part(multipart).await {
        Ok(bytes) => Ok(Ok(bytes)),
        Err(Failure::Avatar(error)) => Ok(Err(error)),
        Err(Failure::Problem(problem)) => Err(problem),
    }
}

/// Stores the picture of the caller and returns the user with its new `avatarUrl`.
///
/// # Errors
///
/// 415 for a body that is not multipart, 404 when nobody has the identifier, 403 for the record of
/// another user, 422 for a missing part or an image that breaks a rule, 413 for a body over its
/// limit and 503 when the picture cannot be stored.
#[utoipa::path(
    post,
    path = "/users/{id}/avatar",
    operation_id = "upload_avatar_http",
    tag = "User",
    summary = "Uploads or replaces the profile photo",
    description = "Owner-only. Send a multipart/form-data request with one file part named \"avatar\". The type is detected from the file bytes (JPEG, PNG or WebP only), the size and the pixel dimensions are limited, and the image is re-encoded to a 512x512 WebP without any metadata (EXIF/GPS included). A previous photo is deleted.",
    params(
        ("id" = String, Path, description = "User identifier", pattern = r"^[^\u0000]+$")
    ),
    request_body(content = inline(AvatarUpload), content_type = "multipart/form-data"),
    responses(
        (status = 200, description = "Photo stored; the user with its new avatarUrl", body = UserOutput, content_type = "application/json"),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "The caller is not the owner"),
        (status = 404, description = "User not found"),
        (status = 413, description = "Request body too large"),
        (status = 415, description = "Unsupported media type"),
        (status = 422, description = "Missing file, oversized file, non-image or unaccepted image type"),
        (status = 429, description = "Too many photo changes"),
        (status = 503, description = "The photo could not be stored; retry later"),
        (status = 500, description = "Internal server error", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn upload_avatar(
    buses: UpdateBuses,
    Caller(principal): Caller,
    ApiPath(id): ApiPath<String>,
    request: Request,
) -> Result<Response, Problem> {
    let headers = request.headers().clone();
    let format = Format::negotiate(&headers)?;
    let upload = part(&headers, Multipart::from_request(request, &()).await).await?;
    buses
        .commands
        .dispatch(UploadAvatar {
            id: id.clone(),
            caller: Some(principal.clone()),
            upload,
            client_address: buses.client.ip_address,
        })
        .await
        .map_err(of_upload)?;
    let view = buses
        .queries
        .ask(GetUser {
            id,
            caller: Some(principal),
        })
        .await
        .map_err(of_read)?;
    Ok(format.item(&view))
}

/// The route of the upload; `S` is the application state that holds the two buses.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
    Arc<dyn CommandBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(upload_avatar))
}

#[cfg(test)]
mod tests;
