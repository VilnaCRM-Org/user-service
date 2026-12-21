//! The cookie that binds a social flow to the browser that started it (`__Host-oauth_flow_binding`).

use std::time::{Duration, SystemTime};

use axum::http::HeaderValue;
use user_domain::social::{FLOW_BINDING_COOKIE, FLOW_COOKIE_PATH};

use crate::http::sign_in::cookie::http_date;

/// How long the binding cookie lives (`OAUTH_STATE_TTL_SECONDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowCookie {
    /// The `Max-Age` of the cookie.
    pub max_age: Duration,
}

impl FlowCookie {
    /// The `Set-Cookie` value that stores `binding` from `now` on, as the `__Host-` prefix needs it
    /// (`Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`, which the `__Host-` prefix needs), or `None` for a token
    /// that is not a valid header value.
    #[must_use]
    pub fn header(&self, binding: &str, now: SystemTime) -> Option<HeaderValue> {
        let expires = http_date(now.checked_add(self.max_age)?)?;
        HeaderValue::try_from(format!(
            "{FLOW_BINDING_COOKIE}={binding}; expires={expires}; Max-Age={}; path={FLOW_COOKIE_PATH}; secure; httponly; samesite=lax",
            self.max_age.as_secs()
        ))
        .ok()
    }
}

#[cfg(test)]
mod tests;
