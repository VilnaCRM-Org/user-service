//! Whether the access token of a service (the OAuth `client_credentials` grant) may still be used.
//!
//! The signature of such a token holds until it expires, so the session gate asks this port, for
//! every request of a `ROLE_SERVICE` token, whether the record of the token is stored, is not
//! revoked and has not expired, and whether its client still exists and is active. The user
//! context has no part in this: the port is the seam to the OAuth context, which the composition
//! root fills.

use std::fmt::Debug;
use std::sync::Arc;

use oauth_domain::client::ClientId;
use oauth_domain::repository::{AccessTokenRepository, ClientRepository};
use oauth_domain::token::TokenId;

/// The store of the tokens could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the service tokens could not be read")]
pub struct ServiceTokensUnavailable;

/// Judges the access tokens of the services.
#[async_trait::async_trait]
pub trait ServiceTokens: Debug + Send + Sync {
    /// Whether the token `token_id` of the client `client_id` is stored, not revoked and not
    /// expired, and the client exists and is active.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceTokensUnavailable`] when a store fails.
    async fn is_usable(
        &self,
        token_id: &str,
        client_id: &str,
    ) -> Result<bool, ServiceTokensUnavailable>;
}

/// The tokens over the OAuth stores.
#[derive(Debug, Clone)]
pub struct OAuthServiceTokens {
    tokens: Arc<dyn AccessTokenRepository>,
    clients: Arc<dyn ClientRepository>,
}

impl OAuthServiceTokens {
    /// The judge over the access tokens and the client registry.
    #[must_use]
    pub fn new(tokens: Arc<dyn AccessTokenRepository>, clients: Arc<dyn ClientRepository>) -> Self {
        Self { tokens, clients }
    }
}

#[async_trait::async_trait]
impl ServiceTokens for OAuthServiceTokens {
    async fn is_usable(
        &self,
        token_id: &str,
        client_id: &str,
    ) -> Result<bool, ServiceTokensUnavailable> {
        let (Ok(token_id), Ok(client_id)) = (TokenId::parse(token_id), ClientId::parse(client_id))
        else {
            return Ok(false);
        };
        let stored = self
            .tokens
            .find(&token_id)
            .await
            .map_err(|_failed| ServiceTokensUnavailable)?;
        // The token must belong to the client that its signed subject names.
        let Some(token) = stored.filter(|token| !token.revoked && token.client == client_id) else {
            return Ok(false);
        };
        let client = self
            .clients
            .find(&token.client)
            .await
            .map_err(|_failed| ServiceTokensUnavailable)?;
        Ok(client.is_some_and(|client| client.active))
    }
}

/// The judge of a service without a database: no token can be vouched for.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableServiceTokens;

#[async_trait::async_trait]
impl ServiceTokens for UnavailableServiceTokens {
    async fn is_usable(
        &self,
        _token_id: &str,
        _client_id: &str,
    ) -> Result<bool, ServiceTokensUnavailable> {
        Err(ServiceTokensUnavailable)
    }
}

#[cfg(test)]
mod tests;
