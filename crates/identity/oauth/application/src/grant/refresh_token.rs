//! The `refresh_token` grant: a client trades a refresh token for a new access token and a new
//! refresh token (League's `RefreshTokenGrant::respondToAccessTokenRequest`).
//!
//! A refresh token is used once. Redeeming it revokes it and the access token it was issued with
//! before the new pair is issued, so a second use of the same token answers `invalid_grant`.
//! The new token may have the scopes of the old one or fewer, never more.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::Client;
use oauth_domain::grant::Grant;
use oauth_domain::repository::{AccessTokenRepository, RefreshTokenRepository};
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use serde::Deserialize;
use shared_domain::Clock;

use super::GrantHandler;
use crate::token_endpoint::access_token::AccessTokenIssuance;
use crate::token_endpoint::client::ClientAuthenticator;
use crate::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use crate::token_endpoint::scopes;
use crate::token_endpoint::sealer::{PayloadSealer, Purpose};
use crate::token_endpoint::{OAuthError, TokenError, TokenRequest, TokenResponse};

const CANNOT_DECRYPT: &str = "Cannot decrypt the refresh token";
const NOT_LINKED: &str = "Token is not linked to client";
const EXPIRED: &str = "Token has expired";
const REVOKED: &str = "Token has been revoked";

/// The payload of a sealed refresh token, as `RefreshTokenIssuance` writes it.
#[derive(Debug, Deserialize)]
struct RefreshPayload {
    client_id: String,
    refresh_token_id: String,
    access_token_id: String,
    scopes: Vec<String>,
    user_id: Option<String>,
    expire_time: u64,
}

/// A refresh token that may be redeemed: it is the client's, has not expired and is not revoked.
#[derive(Debug)]
struct Redeemable {
    id: TokenId,
    /// The access token it was issued with, when its identifier is one.
    access: Option<TokenId>,
    scopes: Vec<String>,
    user: Option<String>,
}

/// The ports of the grant.
#[derive(Debug, Clone)]
pub struct RefreshTokenPorts {
    /// Authenticates the client.
    pub clients: Arc<ClientAuthenticator>,
    /// Opens the sealed refresh token.
    pub sealer: Arc<dyn PayloadSealer>,
    /// The store of the refresh tokens.
    pub refresh_tokens: Arc<dyn RefreshTokenRepository>,
    /// The store of the access tokens.
    pub access_token_store: Arc<dyn AccessTokenRepository>,
    /// Issues the new access token.
    pub access_tokens: Arc<AccessTokenIssuance>,
    /// Issues the new refresh token.
    pub issuance: Arc<RefreshTokenIssuance>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
}

/// Serves `grant_type=refresh_token`.
#[derive(Debug)]
pub struct RefreshTokenGrant {
    ports: RefreshTokenPorts,
}

impl RefreshTokenGrant {
    /// The grant over its ports.
    #[must_use]
    pub const fn new(ports: RefreshTokenPorts) -> Self {
        Self { ports }
    }

    /// League's `validateOldRefreshToken`: the payload of the `refresh_token` of the request,
    /// when it is the token of `client`, has not expired and has not been revoked.
    async fn validate(
        &self,
        request: &TokenRequest,
        client: &Client,
    ) -> Result<Redeemable, TokenError> {
        let sealed = request
            .trimmed("refresh_token")?
            .ok_or_else(|| OAuthError::invalid_request("refresh_token"))?;
        let cannot_decrypt = || OAuthError::invalid_refresh_token(CANNOT_DECRYPT);
        let text = self
            .ports
            .sealer
            .open(Purpose::RefreshToken, sealed)
            .map_err(|_failed| cannot_decrypt())?;
        let payload: RefreshPayload =
            serde_json::from_str(&text).map_err(|_unreadable| cannot_decrypt())?;
        if payload.client_id != client.id.as_str() {
            return Err(OAuthError::invalid_refresh_token(NOT_LINKED).into());
        }
        if payload.expire_time < self.now() {
            return Err(OAuthError::invalid_refresh_token(EXPIRED).into());
        }
        let revoked = || OAuthError::invalid_refresh_token(REVOKED);
        let id = TokenId::parse(&payload.refresh_token_id).map_err(|_malformed| revoked())?;
        // A token that is not stored (removed by the reaper) counts as revoked, as in the bundle.
        let stored = self.ports.refresh_tokens.find(&id).await?;
        if stored.is_none_or(|token| token.revoked) {
            return Err(revoked().into());
        }
        Ok(Redeemable {
            id,
            access: TokenId::parse(&payload.access_token_id).ok(),
            scopes: payload.scopes,
            user: payload.user_id,
        })
    }

    /// The current time in seconds since the epoch.
    fn now(&self) -> u64 {
        self.ports
            .clock
            .now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .as_ref()
            .map_or_default(Duration::as_secs)
    }

    /// The scopes of the new tokens: the ones requested, or those of the old token when none are;
    /// each of them has to be one of the old scopes, and the client has to be allowed it.
    fn scopes(
        request: &TokenRequest,
        token: &Redeemable,
        client: &Client,
    ) -> Result<Vec<Scope>, TokenError> {
        let requested = match request.trimmed("scope")? {
            Some(text) => scopes::parse(text)?,
            None => scopes::parse(&token.scopes.join(" "))?,
        };
        if let Some(widened) = requested
            .iter()
            .find(|scope| !token.scopes.iter().any(|old| old == scope.as_str()))
        {
            return Err(OAuthError::invalid_scope(widened.as_str()).into());
        }
        Ok(scopes::finalize(requested, client)?)
    }

    /// Revokes the old refresh token, then the access token it came with.
    ///
    /// The refresh token is revoked in one step that tells whether this request won it, so of two
    /// requests with the same token only one is answered.
    async fn expire(&self, token: &Redeemable) -> Result<(), TokenError> {
        if !self.ports.refresh_tokens.revoke(&token.id).await? {
            return Err(OAuthError::invalid_refresh_token(REVOKED).into());
        }
        // An access token that was not stored, or is gone, needs no revocation.
        let Some(access_id) = token.access.as_ref() else {
            return Ok(());
        };
        if let Some(mut access) = self.ports.access_token_store.find(access_id).await? {
            access.revoked = true;
            self.ports.access_token_store.save(&access).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl GrantHandler for RefreshTokenGrant {
    fn grant(&self) -> Grant {
        Grant::RefreshToken
    }

    async fn respond(&self, request: &TokenRequest) -> Result<TokenResponse, TokenError> {
        let client = self
            .ports
            .clients
            .authenticate(request, Grant::RefreshToken, false)
            .await?;
        let token = self.validate(request, &client).await?;
        let scopes = Self::scopes(request, &token, &client)?;
        self.expire(&token).await?;
        let access = self
            .ports
            .access_tokens
            .issue(&client, token.user.clone(), scopes.clone())
            .await?;
        let refresh = self
            .ports
            .issuance
            .issue(&client, &access, token.user.as_deref(), &scopes)
            .await?;
        Ok(TokenResponse {
            access_token: access.token,
            expires_in: access.expires_in,
            refresh_token: Some(refresh),
        })
    }
}

#[cfg(test)]
mod tests;
