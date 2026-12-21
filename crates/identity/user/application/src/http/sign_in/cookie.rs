//! The cookie that carries the access token to a browser (`__Host-auth_token`).

use std::time::{Duration, SystemTime};

use axum::http::HeaderValue;
use time::{OffsetDateTime, format_description};

/// The name of the cookie; the `__Host-` prefix demands `Secure`, `Path=/` and no `Domain`.
pub const COOKIE_NAME: &str = "__Host-auth_token";

/// How long the cookie lives, for a sign-in without and with remember-me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthCookie {
    /// The `Max-Age` of a sign-in without remember-me.
    pub standard_max_age: Duration,
    /// The `Max-Age` of a sign-in with remember-me.
    pub remember_me_max_age: Duration,
}

impl AuthCookie {
    /// The `Set-Cookie` value that stores `access_token` from `now` on, in the form Symfony writes
    /// it (`expires`, `Max-Age`, `path`, `secure`, `httponly`, `samesite`), or `None` for a token
    /// that is not a valid header value.
    #[must_use]
    pub fn header(
        &self,
        access_token: &str,
        remember_me: bool,
        now: SystemTime,
    ) -> Option<HeaderValue> {
        let max_age = if remember_me {
            self.remember_me_max_age
        } else {
            self.standard_max_age
        };
        let expires = http_date(now.checked_add(max_age)?)?;
        HeaderValue::try_from(format!(
            "{COOKIE_NAME}={access_token}; expires={expires}; Max-Age={}; path=/; secure; httponly; samesite=lax",
            max_age.as_secs()
        ))
        .ok()
    }
}

/// `Thu, 17 Dec 2026 12:00:00 GMT`.
pub(crate) fn http_date(time: SystemTime) -> Option<String> {
    let format = format_description::parse_borrowed::<2>(
        "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT",
    )
    .ok()?;
    OffsetDateTime::from(time).format(&format).ok()
}

#[cfg(test)]
mod tests;
