//! Issuing access tokens: the record that is stored and the signed token that is returned.

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use oauth_domain::client::Client;
use oauth_domain::repository::AccessTokenRepository;
use oauth_domain::scope::Scope;
use oauth_domain::token::{AccessToken, TokenId};
use shared_domain::{Clock, UuidGenerator};

use super::error::TokenError;

/// The token could not be signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the access token could not be signed")]
pub struct SigningFailed;

/// Signs the access tokens of the server; the composition root implements it with the RS256
/// issuer of the service, so that the service verifies the tokens it hands out.
pub trait AccessTokenSigner: Debug + Send + Sync {
    /// The signed token that stands for `token`, valid from now for `lifetime`.
    ///
    /// # Errors
    ///
    /// Returns [`SigningFailed`] when the token cannot be signed.
    fn sign(&self, token: &AccessToken, lifetime: Duration) -> Result<String, SigningFailed>;
}

/// The settings of the access tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessTokenSettings {
    /// How long a token is valid (`ACCESS_TOKEN_TTL`).
    pub lifetime: Duration,
    /// Whether the record of a token is stored (`OAUTH_PERSIST_ACCESS_TOKEN`).
    pub persist: bool,
}

/// A token that was issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedAccessToken {
    /// The identifier of the token record (the `jti` of the signed token).
    pub id: TokenId,
    /// Whether the record was stored, so that a refresh token may point to it.
    pub stored: bool,
    /// The signed token.
    pub token: String,
    /// Seconds until it expires.
    pub expires_in: u64,
}

/// Revokes the access token `id` in `store`; one that was not stored, or is gone, needs no
/// revocation.
pub(crate) async fn revoke_access(
    store: &dyn AccessTokenRepository,
    id: &TokenId,
) -> Result<(), TokenError> {
    if let Some(mut access) = store.find(id).await? {
        access.revoked = true;
        store.save(&access).await?;
    }
    Ok(())
}

/// Creates, stores and signs access tokens.
#[derive(Debug)]
pub struct AccessTokenIssuance {
    tokens: Arc<dyn AccessTokenRepository>,
    signer: Arc<dyn AccessTokenSigner>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
    settings: AccessTokenSettings,
}

impl AccessTokenIssuance {
    /// The issuance over its ports.
    #[must_use]
    pub fn new(
        tokens: Arc<dyn AccessTokenRepository>,
        signer: Arc<dyn AccessTokenSigner>,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn UuidGenerator>,
        settings: AccessTokenSettings,
    ) -> Self {
        Self {
            tokens,
            signer,
            clock,
            ids,
            settings,
        }
    }

    /// Revokes the token `id` that this service stored; one that was not stored, or is gone, needs
    /// no revocation.
    pub(crate) async fn withdraw(&self, id: &TokenId) -> Result<(), TokenError> {
        revoke_access(self.tokens.as_ref(), id).await
    }

    /// A token of `client` for `scopes`, acting for `user` (the e-mail of the user) when there
    /// is one.
    ///
    /// # Errors
    ///
    /// Returns [`TokenError::Signing`] when the token cannot be signed and
    /// [`TokenError::Unavailable`] when it cannot be stored. The token is signed first, so one
    /// that cannot be signed leaves no record behind.
    pub async fn issue(
        &self,
        client: &Client,
        user: Option<String>,
        scopes: Vec<Scope>,
    ) -> Result<IssuedAccessToken, TokenError> {
        let expiry = self
            .clock
            .now()
            .checked_add(self.settings.lifetime)
            .ok_or(TokenError::Unavailable)?;
        let token = AccessToken::new(self.new_id(), expiry, client.id.clone(), user, scopes);
        let signed = self
            .signer
            .sign(&token, self.settings.lifetime)
            .map_err(TokenError::Signing)?;
        if self.settings.persist {
            self.tokens.save(&token).await?;
        }
        Ok(IssuedAccessToken {
            id: token.id,
            stored: self.settings.persist,
            token: signed,
            expires_in: self.settings.lifetime.as_secs(),
        })
    }

    /// An identifier of 64 hexadecimal characters, from two generated UUIDs.
    fn new_id(&self) -> TokenId {
        TokenId::from_uuids(self.ids.generate(), self.ids.generate())
    }
}

#[cfg(test)]
mod tests;
