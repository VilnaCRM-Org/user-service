//! The ports of the OAuth store: clients, access tokens, authorization codes and refresh tokens.
//!
//! Every method that reads a token hides an expired one, so a token that the reaper has not removed
//! yet is never served.

use std::fmt::Debug;

use crate::client::{Client, ClientId, RedirectUri};
use crate::code::AuthorizationCode;
use crate::grant::Grant;
use crate::scope::Scope;
use crate::token::{AccessToken, RefreshToken, TokenId};

/// The OAuth store could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the OAuth store failed")]
pub struct OAuthStoreError;

/// The criteria of [`ClientRepository::list`]: a client matches when it holds every listed grant,
/// redirect URI and scope. An empty list is no criterion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientFilter {
    /// The grants the client must hold.
    pub grants: Vec<Grant>,
    /// The redirect URIs the client must hold.
    pub redirect_uris: Vec<RedirectUri>,
    /// The scopes the client must hold.
    pub scopes: Vec<Scope>,
}

/// The client registry.
#[async_trait::async_trait]
pub trait ClientRepository: Debug + Send + Sync {
    /// The client `id`, if it exists.
    async fn find(&self, id: &ClientId) -> Result<Option<Client>, OAuthStoreError>;

    /// Creates the client or replaces the one with the same identifier.
    async fn save(&self, client: &Client) -> Result<(), OAuthStoreError>;

    /// Removes the client. Its tokens and codes stay until they expire.
    async fn remove(&self, id: &ClientId) -> Result<(), OAuthStoreError>;

    /// The clients that match `filter`, ordered by identifier.
    async fn list(&self, filter: &ClientFilter) -> Result<Vec<Client>, OAuthStoreError>;
}

/// The access tokens.
#[async_trait::async_trait]
pub trait AccessTokenRepository: Debug + Send + Sync {
    /// The token `id` while it has not expired.
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError>;

    /// Creates the token or replaces the one with the same identifier.
    async fn save(&self, token: &AccessToken) -> Result<(), OAuthStoreError>;

    /// Removes the expired tokens, clears the link of their refresh tokens, and returns how many
    /// tokens went.
    async fn clear_expired(&self) -> Result<u64, OAuthStoreError>;
}

/// The refresh tokens.
#[async_trait::async_trait]
pub trait RefreshTokenRepository: Debug + Send + Sync {
    /// The token `id` while it has not expired.
    async fn find(&self, id: &TokenId) -> Result<Option<RefreshToken>, OAuthStoreError>;

    /// Creates the token or replaces the one with the same identifier.
    async fn save(&self, token: &RefreshToken) -> Result<(), OAuthStoreError>;

    /// Revokes the token `id` if it exists, has not expired and is not revoked yet, and returns
    /// whether this call did.
    ///
    /// The check and the revocation are one step, so of two requests that redeem the same refresh
    /// token only one gets `true`.
    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError>;

    /// Removes the expired tokens and returns how many went.
    async fn clear_expired(&self) -> Result<u64, OAuthStoreError>;
}

/// The authorization codes.
#[async_trait::async_trait]
pub trait AuthorizationCodeRepository: Debug + Send + Sync {
    /// The code `id` while it has not expired.
    async fn find(&self, id: &TokenId) -> Result<Option<AuthorizationCode>, OAuthStoreError>;

    /// Creates the code or replaces the one with the same identifier.
    async fn save(&self, code: &AuthorizationCode) -> Result<(), OAuthStoreError>;

    /// Revokes the code `id` if it exists, has not expired and is not revoked yet, and returns
    /// whether this call did.
    ///
    /// The check and the revocation are one step, so of two requests that redeem the same code
    /// only one gets `true`.
    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError>;

    /// Removes the expired codes and returns how many went.
    async fn clear_expired(&self) -> Result<u64, OAuthStoreError>;
}

/// Revokes the credentials of a user or of a client.
#[async_trait::async_trait]
pub trait CredentialsRevoker: Debug + Send + Sync {
    /// Revokes the access tokens, the authorization codes and, through their access tokens, the
    /// refresh tokens of the user `user_identifier` (the e-mail of the user).
    async fn revoke_for_user(&self, user_identifier: &str) -> Result<(), OAuthStoreError>;

    /// Revokes the access tokens, the authorization codes and, through their access tokens, the
    /// refresh tokens of the client, and leaves the client disabled. It goes in batches, so it can
    /// be repeated after a failure. A client that is not in the registry has nothing revoked.
    async fn revoke_for_client(&self, client: &ClientId) -> Result<(), OAuthStoreError>;

    /// Revokes the access tokens, the authorization codes and the refresh tokens that `client`
    /// issued to the user `user_identifier` (the e-mail of the user), and nothing of the same user
    /// at other clients: the family of a refresh token whose reuse was detected.
    async fn revoke_for_user_and_client(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<(), OAuthStoreError>;

    /// The generation of the family of `user_identifier` at `client`: it grows before
    /// [`Self::revoke_for_user_and_client`] revokes anything, so a refresh that reads it before it
    /// rotates the family and again after it stored the new tokens knows whether a revocation
    /// ran in between, and then revokes the tokens it just stored.
    async fn family_generation(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<i64, OAuthStoreError>;

    /// Revokes what was issued from the authorization code `code` (RFC 6749 section 4.1.2): the
    /// refresh tokens that carry its identifier, the refresh tokens rotated from them (they
    /// inherit it) and the access tokens of all of them. The code is marked as replayed before
    /// anything is revoked, so [`Self::authorization_code_replayed`] answers `true` from then on.
    async fn revoke_for_authorization_code(&self, code: &TokenId) -> Result<(), OAuthStoreError>;

    /// Whether [`Self::revoke_for_authorization_code`] ran for `code`: a redemption that stored
    /// its tokens asks it, and revokes them when a replay raced it.
    async fn authorization_code_replayed(&self, code: &TokenId) -> Result<bool, OAuthStoreError>;
}
