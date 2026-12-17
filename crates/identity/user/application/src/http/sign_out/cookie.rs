//! The answer that clears the cookie of the access token (`ClearAuthCookieResponseFactory`).

use std::time::{Duration, SystemTime};

use axum::http::header::SET_COOKIE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};

use crate::http::sign_in::cookie::{COOKIE_NAME, http_date};

/// How far before now Symfony dates the `expires` of a cookie that it deletes.
const DELETED_BEFORE: Duration = Duration::from_secs(31_536_001);

/// The `Set-Cookie` value that deletes the cookie, as Symfony writes it for an empty value:
/// `deleted`, an `expires` a year in the past, `Max-Age=0`, and the attributes of the cookie that
/// the sign-in sets.
#[must_use]
pub fn cleared_header(now: SystemTime) -> Option<HeaderValue> {
    let since_epoch = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let dated = SystemTime::UNIX_EPOCH.checked_add(since_epoch.saturating_sub(DELETED_BEFORE))?;
    let expires = http_date(dated)?;
    HeaderValue::try_from(format!(
        "{COOKIE_NAME}=deleted; expires={expires}; Max-Age=0; path=/; secure; httponly; samesite=lax"
    ))
    .ok()
}

/// The 204 with an empty body that clears the cookie.
#[must_use]
pub fn cleared_response(now: SystemTime) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Some(header) = cleared_header(now) {
        response.headers_mut().insert(SET_COOKIE, header);
    }
    response
}

#[cfg(test)]
mod tests;
