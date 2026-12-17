//! The token endpoint of `POST /api/oauth/token`.
//!
//! It holds the request, the RFC 6749 errors with the texts of the PHP service (League's
//! `OAuthServerException`), client authentication, scope resolution, the access tokens that are
//! issued, and the dispatch to the grant handlers.
//!
//! A grant is a [`GrantHandler`](crate::grant::GrantHandler) registered with the endpoint, so the
//! refresh-token and authorization-code grants plug in without a change here. The password
//! grant cannot be registered: [`oauth_domain::grant::Grant`] has no such variant, and a request
//! for it is answered like any unknown grant (`unsupported_grant_type`).

pub mod access_token;
pub mod client;
pub mod error;
pub mod refresh_token_issuance;
pub mod request;
pub mod response;
pub mod scopes;
pub mod sealer;

use std::collections::HashMap;
use std::sync::Arc;

use oauth_domain::grant::Grant;

use crate::grant::GrantHandler;

pub use error::{OAuthError, TokenError};
pub use request::{Parameter, TokenRequest};
pub use response::TokenResponse;

/// The token endpoint: finds the grant of a request and lets it answer.
#[derive(Debug)]
pub struct TokenEndpoint {
    handlers: HashMap<Grant, Arc<dyn GrantHandler>>,
}

impl TokenEndpoint {
    /// An endpoint that serves the grants of `handlers`; a later handler of the same grant
    /// replaces the earlier one.
    #[must_use]
    pub fn new(handlers: Vec<Arc<dyn GrantHandler>>) -> Self {
        Self {
            handlers: handlers
                .into_iter()
                .map(|handler| (handler.grant(), handler))
                .collect(),
        }
    }

    /// Answers `request` with the grant its `grant_type` names.
    ///
    /// A missing, non-text, unknown (the password grant included) or not served `grant_type` is
    /// `unsupported_grant_type`.
    ///
    /// # Errors
    ///
    /// Returns the [`TokenError`] of the grant.
    pub async fn respond(&self, request: &TokenRequest) -> Result<TokenResponse, TokenError> {
        let handler = request
            .grant_type()
            .and_then(|name| Grant::parse(name).ok())
            .and_then(|grant| self.handlers.get(&grant));
        match handler {
            Some(handler) => handler.respond(request).await,
            None => Err(OAuthError::unsupported_grant_type().into()),
        }
    }
}

#[cfg(test)]
mod tests;
