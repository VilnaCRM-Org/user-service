//! Client authentication at the token endpoint (League's `AbstractGrant::validateClient`).

use std::sync::Arc;

use oauth_domain::client::{Client, ClientId};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository;
use oauth_domain::secret::ClientSecretHasher;

use super::error::{OAuthError, TokenError};
use super::request::TokenRequest;

/// Finds the client of a request and checks its secret and its grants.
#[derive(Debug)]
pub struct ClientAuthenticator {
    clients: Arc<dyn ClientRepository>,
    hasher: Arc<dyn ClientSecretHasher>,
}

impl ClientAuthenticator {
    /// An authenticator over the client registry and the hasher of the stored secrets.
    #[must_use]
    pub fn new(clients: Arc<dyn ClientRepository>, hasher: Arc<dyn ClientSecretHasher>) -> Self {
        Self { clients, hasher }
    }

    /// The client that `request` authenticates as, for `grant`.
    ///
    /// The credentials are the `client_id` and `client_secret` parameters, each falling back to
    /// the user and the password of the `Basic` header. A client is refused with the same
    /// `invalid_client` whether it is unknown, public while `confidential_only` is set, or, for a
    /// confidential client, inactive, not allowed `grant` or given a wrong secret; a confidential
    /// client without a secret is `invalid_request`, as in League. A public client skips the
    /// active, grant and secret checks, as in League 9.3.0. The redirect URI is the business of the grants that
    /// use one.
    ///
    /// # Errors
    ///
    /// Returns `invalid_request` for a missing or non-text credential, `invalid_client` as above
    /// and [`TokenError::Unavailable`] when the registry fails.
    pub async fn authenticate(
        &self,
        request: &TokenRequest,
        grant: Grant,
        confidential_only: bool,
    ) -> Result<Client, TokenError> {
        let (id, secret) = credentials(request)?;
        let client = self.find(&id).await?;
        if confidential_only && !client.is_confidential() {
            return Err(OAuthError::invalid_client().into());
        }
        if !client.is_confidential() {
            // League 9.3.0 `AbstractGrant::validateClient` runs the repository check (active,
            // grant, secret) for a confidential client only; a public one goes through as found.
            return Ok(client);
        }
        if secret.is_empty() {
            return Err(OAuthError::invalid_request("client_secret").into());
        }
        if !client.active || !client.supports_grant(grant) || !self.secret_matches(&client, &secret)
        {
            return Err(OAuthError::invalid_client().into());
        }
        Ok(client)
    }

    /// The client `id`, active or not; no such client is `invalid_client`.
    async fn find(&self, id: &str) -> Result<Client, TokenError> {
        let Ok(id) = ClientId::parse(id) else {
            return Err(OAuthError::invalid_client().into());
        };
        let found = self.clients.find(&id).await?;
        found.ok_or_else(|| OAuthError::invalid_client().into())
    }

    /// A public client needs no secret; a confidential one needs the one it was registered with.
    fn secret_matches(&self, client: &Client, secret: &str) -> bool {
        client
            .secret
            .as_ref()
            .is_none_or(|stored| self.hasher.matches(secret, stored))
    }
}

/// The client id and the secret of the request: the body wins over the `Basic` header, each
/// parameter on its own, and a blank value counts as absent.
fn credentials(request: &TokenRequest) -> Result<(String, String), OAuthError> {
    let basic = request.basic_credentials();
    let id = request
        .trimmed("client_id")?
        .or_else(|| basic.map(|(user, _password)| user))
        .ok_or_else(|| OAuthError::invalid_request("client_id"))?;
    let secret = request
        .trimmed("client_secret")?
        .or_else(|| basic.map(|(_user, password)| password))
        .unwrap_or_default();
    Ok((id.to_owned(), secret.to_owned()))
}

#[cfg(test)]
mod tests;
