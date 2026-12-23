//! Issuing refresh tokens: the record that is stored and the sealed text that is returned
//! (League's `issueRefreshToken` and the payload of `BearerTokenResponse`).

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::Client;
use oauth_domain::repository::RefreshTokenRepository;
use oauth_domain::scope::Scope;
use oauth_domain::token::{RefreshToken, TokenId};
use serde::Serialize;
use shared_domain::{Clock, UuidGenerator};

use super::access_token::IssuedAccessToken;
use super::error::TokenError;
use super::sealer::{PayloadSealer, Purpose};

/// The payload of a refresh token, in the keys and the order of League.
#[derive(Debug, Serialize)]
struct RefreshPayload<'a> {
    client_id: &'a str,
    refresh_token_id: &'a str,
    access_token_id: &'a str,
    scopes: Vec<&'static str>,
    user_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_id: Option<&'a str>,
    expire_time: u64,
}

/// Who a refresh token is issued for, and what it descends from.
#[derive(Debug, Clone, Copy)]
pub struct Holder<'a> {
    /// The user the token acts for (the e-mail), if any.
    pub user: Option<&'a str>,
    /// The account that holds the address of the user.
    pub account: Option<&'a str>,
    /// The scopes of the token.
    pub scopes: &'a [Scope],
    /// The authorization code the token descends from, when it does: a rotated token passes on
    /// the code of the token it replaces.
    pub code: Option<&'a TokenId>,
}

/// A refresh token that was stored: its record and the text that the client gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedRefreshToken {
    /// The identifier of the record.
    pub id: TokenId,
    /// The sealed token.
    pub sealed: String,
}

/// Creates, stores and seals refresh tokens.
#[derive(Debug)]
pub struct RefreshTokenIssuance {
    tokens: Arc<dyn RefreshTokenRepository>,
    sealer: Arc<dyn PayloadSealer>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
    lifetime: Duration,
}

impl RefreshTokenIssuance {
    /// The issuance over its ports; a refresh token is valid for `lifetime` (`REFRESH_TOKEN_TTL`).
    #[must_use]
    pub fn new(
        tokens: Arc<dyn RefreshTokenRepository>,
        sealer: Arc<dyn PayloadSealer>,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn UuidGenerator>,
        lifetime: Duration,
    ) -> Self {
        Self {
            tokens,
            sealer,
            clock,
            ids,
            lifetime,
        }
    }

    /// Revokes the refresh token `id` that this service stored.
    pub(crate) async fn withdraw(&self, id: &TokenId) -> Result<(), TokenError> {
        self.tokens.revoke(id).await?;
        Ok(())
    }

    /// The refresh token that goes with `access`, issued to `client` for `holder`.
    ///
    /// The record points to the access token only when that one was stored. It is saved last, so a
    /// token that cannot be sealed leaves no record behind.
    ///
    /// # Errors
    ///
    /// Returns [`TokenError::Unavailable`] when the token cannot be stored or sealed.
    pub async fn issue(
        &self,
        client: &Client,
        access: &IssuedAccessToken,
        holder: Holder<'_>,
    ) -> Result<IssuedRefreshToken, TokenError> {
        let Holder {
            user,
            account,
            scopes,
            code,
        } = holder;
        let expiry = self
            .clock
            .now()
            .checked_add(self.lifetime)
            .ok_or(TokenError::Unavailable)?;
        let id = TokenId::from_uuids(self.ids.generate(), self.ids.generate());
        let linked = access.stored.then(|| access.id.clone());
        let payload = RefreshPayload {
            client_id: client.id.as_str(),
            refresh_token_id: id.as_str(),
            access_token_id: access.id.as_str(),
            scopes: scopes.iter().map(|scope| scope.as_str()).collect(),
            user_id: user,
            account_id: account,
            expire_time: expiry
                .duration_since(UNIX_EPOCH)
                .ok()
                .ok_or(TokenError::Unavailable)?
                .as_secs(),
        };
        let text = serde_json::to_string(&payload)
            .ok()
            .ok_or(TokenError::Unavailable)?;
        let sealed = self
            .sealer
            .seal(Purpose::RefreshToken, &text)
            .ok()
            .ok_or(TokenError::Unavailable)?;
        let owner = user.map(str::to_owned);
        self.tokens
            .save(
                &RefreshToken::new(id.clone(), expiry, linked)
                    .with_owner(client.id.clone(), owner)
                    .with_authorization_code(code.cloned()),
            )
            .await?;
        Ok(IssuedRefreshToken { id, sealed })
    }
}

#[cfg(test)]
mod tests;
