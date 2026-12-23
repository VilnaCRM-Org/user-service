//! In-memory ports and builders for the tests of this crate.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::grant::Grant;
use oauth_domain::repository::{
    AccessTokenRepository, ClientFilter, ClientRepository, OAuthStoreError,
};
use oauth_domain::scope::Scope;
use oauth_domain::secret::{ClientSecretHash, ClientSecretHasher};
use oauth_domain::token::{AccessToken, TokenId};
use shared_domain::Clock;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;

use crate::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use crate::token_endpoint::client::ClientAuthenticator;

/// The instant of the tests.
pub(crate) fn now() -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap()
}

/// Hashes a secret by prefixing it, so that a stored value is easy to read in a test.
#[derive(Debug)]
pub(crate) struct FakeHasher;

pub(crate) const DIGEST_OF_SECRET: &str =
    "2bb80d537b1da3e38bd30361aa855686bde0eacd7162fef6a25fe97bf527a25b";

impl ClientSecretHasher for FakeHasher {
    fn hash(&self, _secret: &str) -> ClientSecretHash {
        ClientSecretHash::parse(DIGEST_OF_SECRET).unwrap()
    }

    fn matches(&self, candidate: &str, stored: &ClientSecretHash) -> bool {
        candidate == "secret" && stored.as_str() == DIGEST_OF_SECRET
    }
}

/// A registry over a list, which can be made to fail.
#[derive(Debug, Default)]
pub(crate) struct FakeClients {
    pub(crate) clients: Mutex<Vec<Client>>,
    pub(crate) failing: bool,
}

#[async_trait::async_trait]
impl ClientRepository for FakeClients {
    async fn find(&self, id: &ClientId) -> Result<Option<Client>, OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        Ok(self
            .clients
            .lock()
            .unwrap()
            .iter()
            .find(|client| &client.id == id)
            .cloned())
    }

    async fn save(&self, _client: &Client) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn remove(&self, _id: &ClientId) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn list(&self, _filter: &ClientFilter) -> Result<Vec<Client>, OAuthStoreError> {
        Ok(Vec::new())
    }
}

/// Access tokens in a list, which can be made to fail.
#[derive(Debug, Default)]
pub(crate) struct FakeTokens {
    pub(crate) saved: Mutex<Vec<AccessToken>>,
    pub(crate) failing: bool,
}

#[async_trait::async_trait]
impl AccessTokenRepository for FakeTokens {
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        let saved = self.saved.lock().unwrap();
        Ok(saved.iter().rev().find(|token| &token.id == id).cloned())
    }

    async fn save(&self, token: &AccessToken) -> Result<(), OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        self.saved.lock().unwrap().push(token.clone());
        Ok(())
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        Ok(0)
    }
}

/// A signer that writes what it was given into the token.
#[derive(Debug, Default)]
pub(crate) struct FakeSigner {
    pub(crate) failing: bool,
}

impl AccessTokenSigner for FakeSigner {
    fn sign(&self, token: &AccessToken, lifetime: Duration) -> Result<String, SigningFailed> {
        if self.failing {
            return Err(SigningFailed);
        }
        let scopes: Vec<&str> = token.scopes.iter().map(|scope| scope.as_str()).collect();
        Ok(format!(
            "signed:{}:{}:{}:{}",
            token.client,
            token.id,
            scopes.join(","),
            lifetime.as_secs()
        ))
    }
}

/// Everything a grant test needs, with the knobs the tests turn.
#[derive(Debug)]
pub(crate) struct Fixture {
    pub(crate) tokens: Arc<FakeTokens>,
    pub(crate) authenticator: Arc<ClientAuthenticator>,
    pub(crate) issuance: Arc<AccessTokenIssuance>,
}

/// The settings of the access tokens in the tests.
pub(crate) const SETTINGS: AccessTokenSettings = AccessTokenSettings {
    lifetime: Duration::from_hours(1),
    persist: true,
};

/// The port that fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    None,
    Registry,
    Tokens,
    Signer,
}

/// A fixture over `clients`, with the port of `fault` failing.
pub(crate) fn fixture(
    clients: Vec<Client>,
    fault: Fault,
    settings: AccessTokenSettings,
) -> Fixture {
    let clients = Arc::new(FakeClients {
        clients: Mutex::new(clients),
        failing: fault == Fault::Registry,
    });
    let tokens = Arc::new(FakeTokens {
        saved: Mutex::default(),
        failing: fault == Fault::Tokens,
    });
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(now()));
    Fixture {
        authenticator: Arc::new(ClientAuthenticator::new(
            Arc::<FakeClients>::clone(&clients),
            Arc::new(FakeHasher),
        )),
        issuance: Arc::new(AccessTokenIssuance::new(
            Arc::<FakeTokens>::clone(&tokens),
            Arc::new(FakeSigner {
                failing: fault == Fault::Signer,
            }),
            clock,
            Arc::new(SequenceUuidGenerator::starting_at(1)),
            settings,
        )),
        tokens,
    }
}

/// A fixture whose ports all work.
pub(crate) fn working(clients: Vec<Client>) -> Fixture {
    fixture(clients, Fault::None, SETTINGS)
}

pub(crate) fn client_id(name: &str) -> ClientId {
    ClientId::parse(name).unwrap()
}

/// A confidential client `ClientCredId` with the secret `secret`.
pub(crate) fn confidential() -> Client {
    Client::new(
        client_id("ClientCredId"),
        "Service".to_owned(),
        Some(ClientSecretHash::parse(DIGEST_OF_SECRET).unwrap()),
    )
    .with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()])
    .with_grants(Grant::ALL.to_vec())
}

/// A public client `PublicId`.
pub(crate) fn public() -> Client {
    Client::new(client_id("PublicId"), "Browser".to_owned(), None).with_grants(Grant::ALL.to_vec())
}

/// A confidential client restricted to the grant and the scope given.
pub(crate) fn restricted(grant: Grant, scope: Scope) -> Client {
    confidential()
        .with_grants(vec![grant])
        .with_scopes(vec![scope])
}

#[cfg(test)]
mod tests;
