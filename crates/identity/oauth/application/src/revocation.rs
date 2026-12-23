//! Revoking credentials and clearing the expired ones.
//!
//! Revocation by user and by client end the access tokens, the authorization codes and, through
//! their access tokens, the refresh tokens that were issued. Removing a client is not a
//! revocation: its tokens stay valid until they expire. Clearing removes the tokens that have
//! expired (the bundle's `league:oauth2-server:clear-expired-tokens`); the reaper of the service
//! runs it on a schedule.

use std::sync::Arc;

use oauth_domain::client::ClientId;
use oauth_domain::repository::{
    AccessTokenRepository, AuthorizationCodeRepository, CredentialsRevoker, OAuthStoreError,
    RefreshTokenRepository,
};

/// Revokes the credentials of a user or of a client.
#[derive(Debug, Clone)]
pub struct RevokeCredentials {
    revoker: Arc<dyn CredentialsRevoker>,
}

impl RevokeCredentials {
    /// The use case over the revoker of the store.
    #[must_use]
    pub fn new(revoker: Arc<dyn CredentialsRevoker>) -> Self {
        Self { revoker }
    }

    /// Revokes everything that was issued to the user `user_identifier` (the e-mail of the user).
    ///
    /// # Errors
    ///
    /// Returns [`OAuthStoreError`] when the store fails; nothing is revoked then.
    pub async fn for_user(&self, user_identifier: &str) -> Result<(), OAuthStoreError> {
        self.revoker.revoke_for_user(user_identifier).await
    }

    /// Disables the client and revokes everything that was issued to it, in batches; a client that
    /// is not registered has nothing revoked.
    ///
    /// # Errors
    ///
    /// Returns [`OAuthStoreError`] when the store fails; the batches done stay revoked, and a
    /// repetition ends the rest.
    pub async fn for_client(&self, client: &ClientId) -> Result<(), OAuthStoreError> {
        self.revoker.revoke_for_client(client).await
    }
}

/// Which kinds of expired credentials to clear; none selected means all of them, as in the
/// bundle's command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per kind of credential, as the options of the command"
)]
pub struct Selection {
    /// Clear the expired access tokens.
    pub access_tokens: bool,
    /// Clear the expired refresh tokens.
    pub refresh_tokens: bool,
    /// Clear the expired authorization codes.
    pub authorization_codes: bool,
}

impl Selection {
    /// Whether no kind is named, which selects every kind.
    const fn is_all(self) -> bool {
        !(self.access_tokens || self.refresh_tokens || self.authorization_codes)
    }
}

/// How many credentials of each kind were cleared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cleared {
    /// The access tokens that went.
    pub access_tokens: u64,
    /// The refresh tokens that went.
    pub refresh_tokens: u64,
    /// The authorization codes that went.
    pub authorization_codes: u64,
}

/// Removes the expired access tokens, refresh tokens and authorization codes.
#[derive(Debug, Clone)]
pub struct ClearExpired {
    access_tokens: Arc<dyn AccessTokenRepository>,
    refresh_tokens: Arc<dyn RefreshTokenRepository>,
    codes: Arc<dyn AuthorizationCodeRepository>,
}

impl ClearExpired {
    /// The use case over the three stores.
    #[must_use]
    pub fn new(
        access_tokens: Arc<dyn AccessTokenRepository>,
        refresh_tokens: Arc<dyn RefreshTokenRepository>,
        codes: Arc<dyn AuthorizationCodeRepository>,
    ) -> Self {
        Self {
            access_tokens,
            refresh_tokens,
            codes,
        }
    }

    /// Clears the kinds of `selection`, in the order of the bundle: access tokens, refresh
    /// tokens, authorization codes.
    ///
    /// The refresh tokens of a cleared access token stay, with a null reference to it.
    ///
    /// # Errors
    ///
    /// Returns [`OAuthStoreError`] when a store fails; the kinds before it stay cleared.
    pub async fn run(&self, selection: Selection) -> Result<Cleared, OAuthStoreError> {
        let all = selection.is_all();
        let mut cleared = Cleared::default();
        if selection.access_tokens || all {
            cleared.access_tokens = self.access_tokens.clear_expired().await?;
        }
        if selection.refresh_tokens || all {
            cleared.refresh_tokens = self.refresh_tokens.clear_expired().await?;
        }
        if selection.authorization_codes || all {
            cleared.authorization_codes = self.codes.clear_expired().await?;
        }
        Ok(cleared)
    }
}

#[cfg(test)]
mod tests;
