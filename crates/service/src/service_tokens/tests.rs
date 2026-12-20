use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use oauth_domain::client::Client;
use oauth_domain::repository::{ClientFilter, OAuthStoreError};
use oauth_domain::token::AccessToken;

use super::*;

const TOKEN: &str = "token-1";
const CLIENT: &str = "client-1";

#[derive(Debug, Default)]
struct Tokens {
    stored: Mutex<Vec<AccessToken>>,
    failing: bool,
}

#[async_trait::async_trait]
impl AccessTokenRepository for Tokens {
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|token| &token.id == id)
            .cloned())
    }

    async fn save(&self, _token: &AccessToken) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        Ok(0)
    }
}

#[derive(Debug, Default)]
struct Clients {
    stored: Vec<Client>,
    failing: bool,
}

#[async_trait::async_trait]
impl ClientRepository for Clients {
    async fn find(&self, id: &ClientId) -> Result<Option<Client>, OAuthStoreError> {
        if self.failing {
            return Err(OAuthStoreError);
        }
        Ok(self.stored.iter().find(|client| &client.id == id).cloned())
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

fn token(client: &str, revoked: bool) -> AccessToken {
    let mut token = AccessToken::new(
        TokenId::parse(TOKEN).unwrap(),
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(10))
            .unwrap(),
        ClientId::parse(client).unwrap(),
        None,
        Vec::new(),
    );
    token.revoked = revoked;
    token
}

fn client(active: bool) -> Client {
    let mut client = Client::new(ClientId::parse(CLIENT).unwrap(), "c".to_owned(), None);
    client.active = active;
    client
}

async fn usable(
    tokens: Tokens,
    clients: Clients,
    token_id: &str,
    client_id: &str,
) -> Result<bool, ServiceTokensUnavailable> {
    OAuthServiceTokens::new(Arc::new(tokens), Arc::new(clients))
        .is_usable(token_id, client_id)
        .await
}

fn with(token: AccessToken) -> Tokens {
    Tokens {
        stored: Mutex::new(vec![token]),
        failing: false,
    }
}

fn registry(client: Client) -> Clients {
    Clients {
        stored: vec![client],
        failing: false,
    }
}

#[tokio::test]
async fn a_stored_token_of_an_active_client_is_usable() {
    let answer = usable(
        with(token(CLIENT, false)),
        registry(client(true)),
        TOKEN,
        CLIENT,
    )
    .await;

    assert_eq!(answer, Ok(true));
}

#[tokio::test]
async fn a_revoked_token_is_not_usable() {
    let answer = usable(
        with(token(CLIENT, true)),
        registry(client(true)),
        TOKEN,
        CLIENT,
    )
    .await;

    assert_eq!(answer, Ok(false));
}

#[tokio::test]
async fn an_unknown_token_is_not_usable() {
    let answer = usable(Tokens::default(), registry(client(true)), TOKEN, CLIENT).await;

    assert_eq!(answer, Ok(false));
}

#[tokio::test]
async fn a_token_of_another_client_is_not_usable() {
    let answer = usable(
        with(token("other", false)),
        registry(client(true)),
        TOKEN,
        CLIENT,
    )
    .await;

    assert_eq!(answer, Ok(false));
}

#[tokio::test]
async fn an_inactive_client_makes_its_token_unusable() {
    let answer = usable(
        with(token(CLIENT, false)),
        registry(client(false)),
        TOKEN,
        CLIENT,
    )
    .await;

    assert_eq!(answer, Ok(false));
}

#[tokio::test]
async fn a_client_that_is_gone_makes_its_token_unusable() {
    let answer = usable(
        with(token(CLIENT, false)),
        Clients::default(),
        TOKEN,
        CLIENT,
    )
    .await;

    assert_eq!(answer, Ok(false));
}

#[tokio::test]
async fn identifiers_that_have_no_valid_form_are_not_usable() {
    let answer = usable(Tokens::default(), Clients::default(), "bad id", CLIENT).await;
    let other = usable(Tokens::default(), Clients::default(), TOKEN, "bad id").await;

    assert_eq!((answer, other), (Ok(false), Ok(false)));
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let tokens = Tokens {
        failing: true,
        ..Tokens::default()
    };
    let clients = Clients {
        failing: true,
        ..Clients::default()
    };

    let token_failure = usable(tokens, registry(client(true)), TOKEN, CLIENT).await;
    let client_failure = usable(with(token(CLIENT, false)), clients, TOKEN, CLIENT).await;

    assert_eq!(token_failure, Err(ServiceTokensUnavailable));
    assert_eq!(client_failure, Err(ServiceTokensUnavailable));
}

#[tokio::test]
async fn without_a_database_nothing_is_usable() {
    let answer = UnavailableServiceTokens.is_usable(TOKEN, CLIENT).await;

    assert_eq!(answer, Err(ServiceTokensUnavailable));
}
