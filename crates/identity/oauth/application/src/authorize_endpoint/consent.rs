//! The decision on an authorization request: the `AUTHORIZATION_REQUEST_RESOLVE` event of the
//! bundle, which the listener of the application answers.

use std::fmt::Debug;

use oauth_domain::client::Client;
use oauth_domain::scope::Scope;

use super::owner::ResourceOwner;

/// What the authorization request is about.
#[derive(Debug, Clone, Copy)]
pub struct ConsentRequest<'a> {
    /// The user that is asked.
    pub owner: &'a ResourceOwner,
    /// The client that asks.
    pub client: &'a Client,
    /// The scopes the client asks for.
    pub scopes: &'a [Scope],
}

/// The answer to an authorization request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    /// The owner grants the access: a code is issued.
    Approved,
    /// The owner (or the server) refuses: the client is redirected with `access_denied`.
    Denied,
}

/// Decides whether the resource owner grants the access.
#[async_trait::async_trait]
pub trait AuthorizationConsent: Debug + Send + Sync {
    /// The decision on `request`.
    async fn decide(&self, request: &ConsentRequest<'_>) -> Consent;
}

/// The owner consents by signing in and sending the request: the service has no consent screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImplicitConsent;

#[async_trait::async_trait]
impl AuthorizationConsent for ImplicitConsent {
    async fn decide(&self, _request: &ConsentRequest<'_>) -> Consent {
        Consent::Approved
    }
}

/// Refuses every request: what the bundle does while no listener resolves the event.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeniedConsent;

#[async_trait::async_trait]
impl AuthorizationConsent for DeniedConsent {
    async fn decide(&self, _request: &ConsentRequest<'_>) -> Consent {
        Consent::Denied
    }
}

#[cfg(test)]
mod tests;
