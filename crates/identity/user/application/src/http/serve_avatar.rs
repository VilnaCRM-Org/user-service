//! `GET /api/avatars/{key}`.

use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use shared_application::http::{ApiPath, Problem, ValidationProblem};
use shared_domain::QueryBus;
use user_domain::user::AvatarKey;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::problem::avatar::of_serve;
use crate::query::serve_avatar::ServeAvatar;

/// What a stored avatar is served with: the content never changes behind a key.
const IMMUTABLE: &str = "public, max-age=86400, immutable";

/// The bytes of a WebP image.
#[derive(Debug, utoipa::ToSchema)]
#[schema(value_type = String, format = Binary)]
#[expect(
    dead_code,
    reason = "the type only documents the schema of the response"
)]
pub struct WebpImage(Vec<u8>);

/// Serves a stored, already re-encoded avatar.
///
/// # Errors
///
/// 404 for a key that does not have the key form, that names no object, or with the `s3` driver,
/// and 503 while the store is unavailable.
#[utoipa::path(
    get,
    path = "/avatars/{key}",
    operation_id = "avatar_serve_get",
    tag = "User",
    summary = "Serves a profile photo",
    description = "Public 512x512 WebP image, served by the local driver only.",
    params(
        ("key" = String, Path, description = "Server-generated avatar object key.", pattern = r"^[^\u0000]+$")
    ),
    responses(
        (status = 200, description = "The avatar image.", body = inline(WebpImage), content_type = "image/webp"),
        (status = 404, description = "No avatar is stored under this key.", body = Problem, content_type = "application/problem+json"),
        (status = 422, description = "The key holds the NUL character", body = ValidationProblem, content_type = "application/problem+json"),
        (status = 503, description = "The avatar storage is temporarily unavailable.", body = Problem, content_type = "application/problem+json"),
    ),
)]
pub async fn serve_avatar(
    State(queries): State<Arc<dyn QueryBus>>,
    ApiPath(key): ApiPath<String>,
) -> Result<Response, Problem> {
    let Ok(key) = AvatarKey::parse(&key) else {
        return Err(Problem::not_found());
    };
    let image = queries.ask(ServeAvatar { key }).await.map_err(of_serve)?;
    let length = HeaderValue::from(image.0.len());
    let mut response = (StatusCode::OK, image.0).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_LENGTH, length);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/webp"));
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("inline; filename=\"avatar.webp\""),
    );
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static(IMMUTABLE));
    Ok(response)
}

/// The route of the serving; `S` is the application state that holds the query bus.
pub fn router<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<dyn QueryBus>: FromRef<S>,
{
    OpenApiRouter::new().routes(routes!(serve_avatar))
}

#[cfg(test)]
mod tests;
