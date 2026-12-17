//! The cookie that carries the access token to a browser (`__Host-auth_token`).

use std::time::Duration;

use axum::http::HeaderValue;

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
    /// The `Set-Cookie` value that stores `access_token`, or `None` for a token that is not a
    /// valid header value.
    #[must_use]
    pub fn header(&self, access_token: &str, remember_me: bool) -> Option<HeaderValue> {
        let max_age = if remember_me {
            self.remember_me_max_age
        } else {
            self.standard_max_age
        };
        HeaderValue::try_from(format!(
            "{COOKIE_NAME}={access_token}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={}",
            max_age.as_secs()
        ))
        .ok()
    }
}

#[cfg(test)]
mod tests;
