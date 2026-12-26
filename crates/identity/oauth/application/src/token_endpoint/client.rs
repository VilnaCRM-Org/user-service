//! Client authentication at the token endpoint (League's `AbstractGrant::validateClient`).

use std::sync::Arc;

use oauth_domain::client::{Client, ClientId};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository;
use oauth_domain::secret::{ClientSecretHash, ClientSecretHasher};

use super::error::{OAuthError, TokenError};
use super::request::TokenRequest;

/// The hint of a request that authenticates its client in two ways (RFC 6749 §2.3).
const ONE_AUTHENTICATION_METHOD: &str =
    "Authenticate with the `Authorization` header or with `client_secret`, not both";

/// What the secret of an unknown client is compared with.
const NO_SECRET: [u8; 32] = [0; 32];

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
    /// A request authenticates in one way (RFC 6749 §2.3): the `Basic` header, or the
    /// `client_id` and `client_secret` parameters. A `client_id` next to the header must name
    /// the client of the header. A client is refused with the same `invalid_client` whether it is
    /// unknown, public while `confidential_only` is set, or, for a confidential client, given a
    /// wrong secret; an inactive client, or one not allowed `grant`, is refused the same way,
    /// public or not; a confidential client without a secret is `invalid_request`, as in League.
    /// Every lookup costs one secret comparison, known client or not.
    ///
    /// League 9.3.0 runs the repository check (active, grant, secret) for a confidential client
    /// only, so a deactivated or grant-restricted public client still got tokens from PHP. This
    /// service refuses it: deactivating a client or restricting its grants is the operator's
    /// decision, and no client that works as registered can see the difference. The redirect URI is the
    /// business of the grants that use one.
    ///
    /// # Errors
    ///
    /// Returns `invalid_request` for a missing or non-text credential and for two ways of
    /// authenticating, `invalid_client` as above and [`TokenError::Unavailable`] when the
    /// registry fails.
    pub async fn authenticate(
        &self,
        request: &TokenRequest,
        grant: Grant,
        confidential_only: bool,
    ) -> Result<Client, TokenError> {
        let (id, secret) = credentials(request)?;
        let found = self.find(&id).await?;
        let matched = self.secret_matches(found.as_ref(), &secret);
        let Some(client) = found else {
            return Err(OAuthError::invalid_client().into());
        };
        let confidential = client.is_confidential();
        if confidential_only && !confidential {
            return Err(OAuthError::invalid_client().into());
        }
        if confidential && secret.is_empty() {
            return Err(OAuthError::invalid_request("client_secret").into());
        }
        let secret_refused = confidential && !matched;
        if !client.active || !client.supports_grant(grant) || secret_refused {
            return Err(OAuthError::invalid_client().into());
        }
        Ok(client)
    }

    /// The client `id`, active or not.
    async fn find(&self, id: &str) -> Result<Option<Client>, TokenError> {
        let Ok(id) = ClientId::parse(id) else {
            return Ok(None);
        };
        Ok(self.clients.find(&id).await?)
    }

    /// Whether `secret` is the one `client` was registered with; a client that is unknown or
    /// public is compared with a digest that stands for none.
    fn secret_matches(&self, client: Option<&Client>, secret: &str) -> bool {
        let none = ClientSecretHash::from_digest(NO_SECRET);
        let stored = client.and_then(|client| client.secret.as_ref());
        self.hasher.matches(secret, stored.unwrap_or(&none))
    }
}

/// The client id and the secret of the request: from the `Basic` header, or else from the body;
/// a blank body value counts as absent.
fn credentials(request: &TokenRequest) -> Result<(String, String), OAuthError> {
    let id = request.trimmed("client_id")?;
    let secret = request.trimmed("client_secret")?;
    let Some((user, password)) = request.basic_credentials() else {
        let id = id.ok_or_else(|| OAuthError::invalid_request("client_id"))?;
        return Ok((id.to_owned(), secret.unwrap_or_default().to_owned()));
    };
    if secret.is_some() {
        return Err(OAuthError::invalid_request_hint(ONE_AUTHENTICATION_METHOD));
    }
    if id.is_some_and(|id| id != user) {
        return Err(OAuthError::invalid_request("client_id"));
    }
    Ok((user.to_owned(), password.to_owned()))
}

#[cfg(test)]
mod tests;
