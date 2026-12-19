//! The client that a request came from: its address and its user agent.

use std::convert::Infallible;
use std::future::{Future, ready};
use std::net::IpAddr;

use axum::extract::FromRequestParts;
use axum::http::header::USER_AGENT;
use axum::http::request::Parts;

/// The resolved address of the client, a request extension that the pipeline of the service sets:
/// the peer, or what a trusted gateway says (PHP `TRUSTED_PROXIES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddress(pub IpAddr);

/// What a use case records about the client of a request: the address and the user agent, each as
/// text and empty when the request has none (PHP `getClientIp() ?? ''` and
/// `headers->get('User-Agent') ?? ''`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientDetails {
    /// The address of the client.
    pub ip_address: String,
    /// The `User-Agent` header.
    pub user_agent: String,
}

impl<S: Send + Sync> FromRequestParts<S> for ClientDetails {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        ready(Ok(Self {
            ip_address: parts
                .extensions
                .get::<ClientAddress>()
                .map_or_default(|client| client.0.to_string()),
            user_agent: parts
                .headers
                .get(USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned(),
        }))
    }
}

#[cfg(test)]
mod tests;
