//! The `client_credentials` grant: a confidential client asks for a token for itself.
//!
//! The token acts for no user; it carries the role `ROLE_SERVICE` and the scopes of the request.

use std::sync::Arc;

use oauth_domain::grant::Grant;

use super::GrantHandler;
use crate::token_endpoint::access_token::AccessTokenIssuance;
use crate::token_endpoint::client::ClientAuthenticator;
use crate::token_endpoint::scopes;
use crate::token_endpoint::{TokenError, TokenRequest, TokenResponse};

/// Serves `grant_type=client_credentials`.
#[derive(Debug)]
pub struct ClientCredentialsGrant {
    clients: Arc<ClientAuthenticator>,
    issuance: Arc<AccessTokenIssuance>,
}

impl ClientCredentialsGrant {
    /// The grant over the client authentication and the issuance of access tokens.
    #[must_use]
    pub const fn new(
        clients: Arc<ClientAuthenticator>,
        issuance: Arc<AccessTokenIssuance>,
    ) -> Self {
        Self { clients, issuance }
    }
}

#[async_trait::async_trait]
impl GrantHandler for ClientCredentialsGrant {
    fn grant(&self) -> Grant {
        Grant::ClientCredentials
    }

    async fn respond(&self, request: &TokenRequest) -> Result<TokenResponse, TokenError> {
        let client = self
            .clients
            .authenticate(request, Grant::ClientCredentials, true)
            .await?;
        let scopes = scopes::resolve(request, &client)?;
        let issued = self.issuance.issue(&client, None, scopes).await?;
        Ok(TokenResponse {
            access_token: issued.token,
            expires_in: issued.expires_in,
            refresh_token: None,
        })
    }
}

#[cfg(test)]
mod tests;
