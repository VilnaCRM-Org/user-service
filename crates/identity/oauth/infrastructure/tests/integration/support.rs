//! Builders shared by the tests: a clock, the identifiers and sample rows.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::code::AuthorizationCode;
use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use oauth_domain::token::{AccessToken, RefreshToken, TokenId};
use shared_domain::Clock;
use test_support::clock::FakeClock;

/// The instant the fake clock shows.
pub(crate) fn now() -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap()
}

/// The instant `span` after [`now`].
pub(crate) fn after(span: Duration) -> SystemTime {
    now().checked_add(span).unwrap()
}

/// A clock standing at [`now`], as the concrete type (to advance it) and as the port.
pub(crate) fn clock() -> (Arc<FakeClock>, Arc<dyn Clock>) {
    let clock = Arc::new(FakeClock::at(now()));
    let port: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    (clock, port)
}

pub(crate) fn client_id(value: &str) -> ClientId {
    ClientId::parse(value).unwrap()
}

pub(crate) fn token_id(value: &str) -> TokenId {
    TokenId::parse(value).unwrap()
}

/// A confidential client with every list filled.
pub(crate) fn client(id: &str) -> Client {
    Client::new(
        client_id(id),
        format!("Client {id}"),
        Some(oauth_domain::secret::ClientSecretHash::from_digest([7; 32])),
    )
    .with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()])
    .with_grants(vec![Grant::AuthorizationCode, Grant::RefreshToken])
    .with_scopes(vec![Scope::Email, Scope::Profile])
}

/// An access token of `client` that expires an hour after [`now`].
pub(crate) fn access_token(id: &str, client: &str, user: Option<&str>) -> AccessToken {
    AccessToken::new(
        token_id(id),
        after(Duration::from_hours(1)),
        client_id(client),
        user.map(str::to_owned),
        vec![Scope::Email],
    )
}

/// An authorization code of `client` that expires ten minutes after [`now`].
pub(crate) fn code(id: &str, client: &str, user: Option<&str>) -> AuthorizationCode {
    AuthorizationCode::new(
        token_id(id),
        after(Duration::from_mins(10)),
        client_id(client),
        user.map(str::to_owned),
        vec![Scope::Email, Scope::Profile],
    )
}

/// A refresh token that expires thirty days after [`now`].
pub(crate) fn refresh_token(id: &str, access_token: Option<&str>) -> RefreshToken {
    RefreshToken::new(
        token_id(id),
        after(Duration::from_hours(24 * 30)),
        access_token.map(token_id),
    )
}
