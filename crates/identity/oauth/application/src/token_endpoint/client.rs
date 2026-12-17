//! Client authentication at the token endpoint (League's `AbstractGrant::validateClient`).

use std::sync::Arc;

use oauth_domain::client::{Client, ClientId};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository;
use oauth_domain::secret::ClientSecretHasher;

use super::error::{OAuthError, TokenError};
use super::request::{Parameter, TokenRequest};

/// Finds the client of a request and checks its secret, its grants and its redirect URI.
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
    /// `invalid_client` whether it is unknown, inactive, not allowed `grant`, public while
    /// `confidential_only` is set, given a wrong or missing secret, or given a redirect URI it
    /// has not registered.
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
        if !client.supports_grant(grant) || !self.secret_matches(&client, secret.as_deref()) {
            return Err(OAuthError::invalid_client().into());
        }
        if let Some(uri) = request.text("redirect_uri")?
            && !client.has_redirect_uri(uri)
        {
            return Err(OAuthError::invalid_client().into());
        }
        Ok(client)
    }

    /// The active client `id`; no such client is `invalid_client`.
    async fn find(&self, id: &str) -> Result<Client, TokenError> {
        let Ok(id) = ClientId::parse(id) else {
            return Err(OAuthError::invalid_client().into());
        };
        match self.clients.find(&id).await? {
            Some(client) if client.active => Ok(client),
            Some(_) | None => Err(OAuthError::invalid_client().into()),
        }
    }

    /// A public client needs no secret; a confidential one needs the one it was registered with.
    fn secret_matches(&self, client: &Client, secret: Option<&str>) -> bool {
        client
            .secret
            .as_ref()
            .is_none_or(|stored| self.hasher.matches(secret.unwrap_or_default(), stored))
    }
}

/// The client id and the secret of the request: the body wins over the `Basic` header, each
/// parameter on its own.
fn credentials(request: &TokenRequest) -> Result<(String, Option<String>), OAuthError> {
    let basic = request.basic_credentials();
    let id = match request.parameter("client_id") {
        Some(Parameter::Text(id)) => id.clone(),
        Some(Parameter::Other) => return Err(OAuthError::invalid_request("client_id")),
        None => basic
            .map(|(user, _password)| user.to_owned())
            .ok_or_else(|| OAuthError::invalid_request("client_id"))?,
    };
    let secret = match request.parameter("client_secret") {
        Some(Parameter::Text(secret)) => Some(secret.clone()),
        Some(Parameter::Other) => return Err(OAuthError::invalid_request("client_secret")),
        None => basic.map(|(_user, password)| password.to_owned()),
    };
    Ok((id, secret))
}

#[cfg(test)]
mod tests;
