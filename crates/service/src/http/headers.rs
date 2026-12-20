//! The security headers and the cache policy of every response (PHP `SecurityHeadersResponseListener`).

use axum::extract::Request;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, ETAG, LAST_MODIFIED, REFERRER_POLICY, SERVER,
    STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;

/// Default value of `content-security-policy`; a page with its own policy sets it first.
pub const DEFAULT_CONTENT_SECURITY_POLICY: &str = "default-src 'none'; frame-ancestors 'none'";

/// Default value of `referrer-policy`; a response that carries a code or a token sets a stricter one.
const DEFAULT_REFERRER_POLICY: &str = "strict-origin-when-cross-origin";
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");
const AVATAR_PREFIX: &str = "/api/avatars/";

const FIXED: [(HeaderName, &str); 4] = [
    (
        STRICT_TRANSPORT_SECURITY,
        "max-age=31536000; includeSubDomains",
    ),
    (X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (X_FRAME_OPTIONS, "DENY"),
    (
        PERMISSIONS_POLICY,
        "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
    ),
];

/// Sets the security headers, removes `Server` and makes the response uncacheable.
///
/// A successful avatar serve keeps its own cache headers. The content security policy is only
/// set when the handler gave none, so the documentation and the explorer keep their own; so is
/// the referrer policy, so a redirect that carries an authorization code can say `no-referrer`.
pub async fn secure_response(request: Request, next: Next) -> Response {
    let avatar = request.uri().path().starts_with(AVATAR_PREFIX);
    let mut response = next.run(request).await;
    let cacheable = avatar && response.status().is_success();
    let headers = response.headers_mut();
    for (name, value) in FIXED {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
        .entry(REFERRER_POLICY)
        .or_insert(HeaderValue::from_static(DEFAULT_REFERRER_POLICY));
    headers
        .entry(CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(DEFAULT_CONTENT_SECURITY_POLICY));
    headers.remove(SERVER);
    if !cacheable {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.remove(ETAG);
        headers.remove(LAST_MODIFIED);
    }
    response
}

#[cfg(test)]
mod tests;
