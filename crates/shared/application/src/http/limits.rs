//! The size limit of a request body (PHP `RequestBodySizeLimitListener`).

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::CONTENT_LENGTH;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use tower::{Layer as _, ServiceExt as _};

use super::problem::Problem;

/// Room a multipart envelope needs on top of the largest avatar.
const MULTIPART_OVERHEAD_BYTES: usize = 1_048_576;
const USERS_PREFIX: &str = "/api/users/";
const AVATAR_SUFFIX: &str = "/avatar";

/// The two limits: every body, and an avatar upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyLimits {
    /// Largest body of any request in bytes.
    pub max_body: usize,
    /// Largest avatar in bytes, before the multipart overhead.
    pub avatar_max: usize,
}

impl BodyLimits {
    /// The limit of the request to `path`: the larger of the general limit and the avatar limit
    /// plus the multipart overhead for `/api/users/{id}/avatar`.
    #[must_use]
    pub fn limit_for(&self, path: &str) -> usize {
        if is_avatar_upload(path) {
            self.max_body
                .max(self.avatar_max.saturating_add(MULTIPART_OVERHEAD_BYTES))
        } else {
            self.max_body
        }
    }
}

fn is_avatar_upload(path: &str) -> bool {
    path.strip_prefix(USERS_PREFIX)
        .and_then(|rest| rest.strip_suffix(AVATAR_SUFFIX))
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

/// Answers 413 when `Content-Length` exceeds the limit, and limits the bytes the handler reads.
pub async fn limit_body(
    State(limits): State<BodyLimits>,
    request: Request,
    next: Next,
) -> Response {
    let limit = limits.limit_for(request.uri().path());
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());
    if declared.is_some_and(|length| length > limit) {
        return Problem::too_large().into_response();
    }
    DefaultBodyLimit::max(limit)
        .layer(next)
        .oneshot(request)
        .await
        .unwrap_or_else(|never| match never {})
}

#[cfg(test)]
mod tests;
