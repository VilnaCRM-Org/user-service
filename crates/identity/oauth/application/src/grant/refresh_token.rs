//! The `refresh_token` grant: a client trades a refresh token for a new access token and a new
//! refresh token (League's `RefreshTokenGrant::respondToAccessTokenRequest`).
//!
//! A refresh token is used once. Redeeming it revokes it and the access token it was issued with
//! before the new pair is issued, so a second use of the same token answers `invalid_grant` and
//! revokes every credential that the client issued to the user (RFC 9700 §4.14.2): the reuse of a
//! rotated token means that a copy of it leaked. A token that is unknown, expired or forged
//! revokes nothing, because it cannot be attributed to a user.
//! The new token may have the scopes of the old one or fewer, never more.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::Client;
use oauth_domain::grant::Grant;
use oauth_domain::repository::{AccessTokenRepository, CredentialsRevoker, RefreshTokenRepository};
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use serde::Deserialize;
use shared_domain::Clock;

use super::GrantHandler;
use crate::authorize_endpoint::owner::{Account, OwnerDirectory};
use crate::token_endpoint::access_token::{AccessTokenIssuance, IssuedAccessToken};
use crate::token_endpoint::client::ClientAuthenticator;
use crate::token_endpoint::refresh_token_issuance::{Holder, RefreshTokenIssuance};
use crate::token_endpoint::scopes;
use crate::token_endpoint::sealer::{PayloadSealer, Purpose};
use crate::token_endpoint::{OAuthError, TokenError, TokenRequest, TokenResponse};

const CANNOT_DECRYPT: &str = "Cannot decrypt the refresh token";
const NOT_LINKED: &str = "Token is not linked to client";
const EXPIRED: &str = "Token has expired";
const REVOKED: &str = "Token has been revoked";
const OWNER_CHANGED: &str = "The resource owner of the token no longer exists";

/// The payload of a sealed refresh token, as `RefreshTokenIssuance` writes it.
#[derive(Debug, Deserialize)]
struct RefreshPayload {
    client_id: String,
    refresh_token_id: String,
    access_token_id: String,
    scopes: Vec<String>,
    user_id: Option<String>,
    /// Absent from a token that an earlier version sealed.
    #[serde(default)]
    account_id: Option<String>,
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
    /// The account that the token was issued for, when it says.
    account_id: Option<String>,
    /// The account that held the address before the token was looked up.
    account: Option<Account>,
    /// The authorization code the token descends from; the new tokens inherit it.
    code: Option<TokenId>,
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
    /// Revokes the credentials of a user at a client when a rotated refresh token is presented
    /// again.
    pub credentials: Arc<dyn CredentialsRevoker>,
    /// The accounts of the resource owners: a user token is refused once its owner is gone or has
    /// another address.
    pub owners: Arc<dyn OwnerDirectory>,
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
        // Read before the stored token: a change of the credentials that commits from here on is
        // told apart by what the account says then, and one that committed before is seen by the
        // reads that follow.
        // A failure of the read is answered after the reuse check, which does not need it.
        let account = match payload.user_id.as_deref() {
            Some(user) => self.ports.owners.account(user).await,
            None => Ok(None),
        };
        // A token that is not stored (removed by the reaper) counts as revoked, as in the bundle.
        let stored = self.ports.refresh_tokens.find(&id).await?;
        let code = match stored {
            None => return Err(revoked().into()),
            Some(token) if token.revoked => {
                // A stored token that was revoked is a rotated one presented again.
                self.reuse_detected(
                    client,
                    payload.user_id.as_deref(),
                    payload.account_id.as_deref(),
                )
                .await?;
                return Err(revoked().into());
            }
            Some(token) => token.authorization_code,
        };
        let account = account.map_err(|_unavailable| TokenError::Unavailable)?;
        Ok(Redeemable {
            id,
            access: TokenId::parse(&payload.access_token_id).ok(),
            scopes: payload.scopes,
            user: payload.user_id,
            account_id: payload.account_id,
            account,
            code,
        })
    }

    /// A refresh token that rotation already revoked came back (RFC 9700 §4.14.2): either the
    /// client or a thief holds a copy of it, and the two cannot be told apart, so everything that
    /// `client` issued to the user is revoked, the tokens that the rotation issued included.
    ///
    /// The user comes from the sealed payload of a token that is stored, so it is authentic. A
    /// token without a user (it was issued to the client itself) has no family to revoke.
    ///
    /// The owner that is gone has no family either: everything issued to that address is revoked
    /// without a generation, so that the rows that the removal of the account deleted are not
    /// written again. An address that another account holds by now has nothing of the old owner
    /// left to revoke. A directory that cannot answer revokes the family as for a live owner.
    async fn reuse_detected(
        &self,
        client: &Client,
        user: Option<&str>,
        issued_for: Option<&str>,
    ) -> Result<(), TokenError> {
        let Some(user) = user else {
            return Ok(());
        };
        match self.ports.owners.account(user).await {
            Ok(None) => self.ports.credentials.revoke_for_user(user).await?,
            Ok(Some(holder)) if issued_for.is_some_and(|id| id != holder.id) => {}
            Ok(Some(_)) | Err(_) => {
                self.ports
                    .credentials
                    .revoke_for_user_and_client(user, &client.id)
                    .await?;
            }
        }
        Ok(())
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

    /// A refresh token of a user is good only while the account it was issued for still holds the
    /// address; otherwise the token, and the family of an owner that is gone, are revoked.
    async fn confirm_owner_present(
        &self,
        client: &Client,
        token: &Redeemable,
    ) -> Result<(), TokenError> {
        if token.user.is_none() {
            return Ok(());
        }
        let Some(account) = token.account.as_ref() else {
            return Err(self.refuse_gone(client, token).await);
        };
        if token
            .account_id
            .as_deref()
            .is_some_and(|id| id != account.id)
        {
            self.ports.refresh_tokens.revoke(&token.id).await?;
            return Err(OAuthError::invalid_refresh_token(OWNER_CHANGED).into());
        }
        Ok(())
    }

    /// The same, asked after the new tokens were stored: it waits for a change of the account that
    /// is still open, whose revocation did not see them. A change that ended the credentials of the
    /// account since it was first read, or removed the account, revokes what was stored.
    async fn confirm_owner_settled(
        &self,
        client: &Client,
        token: &Redeemable,
        stored: (&IssuedAccessToken, &TokenId),
    ) -> Result<(), TokenError> {
        let Some(user) = token.user.as_deref() else {
            return Ok(());
        };
        let Ok(settled) = self.ports.owners.settled_account(user).await else {
            // Nothing of the pair reaches the client, so none of it stays usable if it can be
            // helped; the failure of the check is the answer either way.
            let _best_effort = self.revoke_stored(stored).await;
            return Err(TokenError::Unavailable);
        };
        if settled == token.account {
            return Ok(());
        }
        self.revoke_stored(stored).await?;
        match settled {
            None => Err(self.refuse_gone(client, token).await),
            Some(holder) if token.account.as_ref().is_none_or(|old| old.id != holder.id) => {
                Err(OAuthError::invalid_refresh_token(OWNER_CHANGED).into())
            }
            Some(_) => Err(OAuthError::invalid_refresh_token(REVOKED).into()),
        }
    }

    /// The refusal of a token whose owner is gone, after its family and itself were revoked.
    async fn refuse_gone(&self, client: &Client, token: &Redeemable) -> TokenError {
        let revoked = async {
            self.reuse_detected(client, token.user.as_deref(), token.account_id.as_deref())
                .await?;
            self.ports.refresh_tokens.revoke(&token.id).await?;
            Ok::<_, TokenError>(())
        };
        match revoked.await {
            Ok(()) => OAuthError::invalid_refresh_token(OWNER_CHANGED).into(),
            Err(failed) => failed,
        }
    }

    /// Revokes the pair that this request stored.
    async fn revoke_stored(
        &self,
        (access, refresh): (&IssuedAccessToken, &TokenId),
    ) -> Result<(), TokenError> {
        self.ports.refresh_tokens.revoke(refresh).await?;
        self.revoke_access(&access.id).await
    }

    /// Revokes the access token `id`; one that was not stored, or is gone, needs no revocation.
    async fn revoke_access(&self, id: &TokenId) -> Result<(), TokenError> {
        if let Some(mut access) = self.ports.access_token_store.find(id).await? {
            access.revoked = true;
            self.ports.access_token_store.save(&access).await?;
        }
        Ok(())
    }

    /// The generation of the family of the user of `token` at `client`, before the rotation.
    async fn generation(&self, client: &Client, token: &Redeemable) -> Result<i64, TokenError> {
        match token.user.as_deref() {
            Some(user) => Ok(self
                .ports
                .credentials
                .family_generation(user, &client.id)
                .await?),
            None => Ok(0),
        }
    }

    /// The new tokens are stored; when a revocation of the family ran since the rotation began,
    /// a concurrent reuse of the rotated token revoked the family before they existed, so they are
    /// revoked now and the request is refused.
    async fn confirm_family(
        &self,
        client: &Client,
        token: &Redeemable,
        before: i64,
    ) -> Result<(), TokenError> {
        if self.generation(client, token).await? == before {
            return Ok(());
        }
        self.reuse_detected(client, token.user.as_deref(), token.account_id.as_deref())
            .await?;
        Err(OAuthError::invalid_refresh_token(REVOKED).into())
    }

    /// The new tokens are stored; when the authorization code they descend from was redeemed a
    /// second time since the rotation began, that revocation did not see them, so they are
    /// revoked now and the request is refused.
    async fn confirm_code(&self, token: &Redeemable) -> Result<(), TokenError> {
        let Some(code) = token.code.as_ref() else {
            return Ok(());
        };
        if !self
            .ports
            .credentials
            .authorization_code_replayed(code)
            .await?
        {
            return Ok(());
        }
        self.ports
            .credentials
            .revoke_for_authorization_code(code)
            .await?;
        Err(OAuthError::invalid_refresh_token(REVOKED).into())
    }

    /// Revokes the old refresh token, then the access token it came with.
    ///
    /// The refresh token is revoked in one step that tells whether this request won it, so of two
    /// requests with the same token only one is answered.
    async fn expire(&self, client: &Client, token: &Redeemable) -> Result<(), TokenError> {
        if !self.ports.refresh_tokens.revoke(&token.id).await? {
            // Another request redeemed the same token first: a second use all the same.
            self.reuse_detected(client, token.user.as_deref(), token.account_id.as_deref())
                .await?;
            return Err(OAuthError::invalid_refresh_token(REVOKED).into());
        }
        match token.access.as_ref() {
            Some(access_id) => self.revoke_access(access_id).await,
            None => Ok(()),
        }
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
        self.confirm_owner_present(&client, &token).await?;
        let generation = self.generation(&client, &token).await?;
        self.expire(&client, &token).await?;
        let access = self
            .ports
            .access_tokens
            .issue(&client, token.user.clone(), scopes.clone())
            .await?;
        let refresh = self
            .ports
            .issuance
            .issue(
                &client,
                &access,
                Holder {
                    user: token.user.as_deref(),
                    account: token.account.as_ref().map(|account| account.id.as_str()),
                    scopes: &scopes,
                    code: token.code.as_ref(),
                },
            )
            .await?;
        // Asked again now that the tokens are stored: the revocation of a change of the account
        // that ran meanwhile did not see them. The check waits for a change that has not
        // committed, and comes before the generation, whose rows a removal deleted.
        self.confirm_owner_settled(&client, &token, (&access, &refresh.id))
            .await?;
        self.confirm_family(&client, &token, generation).await?;
        self.confirm_code(&token).await?;
        Ok(TokenResponse {
            access_token: access.token,
            expires_in: access.expires_in,
            refresh_token: Some(refresh.sealed),
        })
    }
}

#[cfg(test)]
mod tests;
