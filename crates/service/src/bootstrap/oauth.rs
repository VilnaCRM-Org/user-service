//! The OAuth server of the service: the token endpoint over the OAuth tables, the secret hasher
//! and the RS256 issuer of the access tokens.

use std::sync::Arc;
use std::time::Duration;

use oauth_application::grant::GrantHandler;
use oauth_application::grant::client_credentials::ClientCredentialsGrant;
use oauth_application::http::OAuthState;
use oauth_application::token_endpoint::TokenEndpoint;
use oauth_application::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use oauth_application::token_endpoint::client::ClientAuthenticator;
use oauth_domain::token::AccessToken;
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use shared_domain::{Clock, UuidGenerator};
use sqlx::PgPool;
use user_domain::access_token::AccessTokenIssuer;

use crate::config::Config;

/// Signs the access tokens of the OAuth server with the access-token issuer of the service, so
/// that the verifier of the service accepts them as tokens with the role `ROLE_SERVICE`.
#[derive(Debug)]
struct ServiceTokenSigner {
    issuer: Arc<dyn AccessTokenIssuer>,
}

impl AccessTokenSigner for ServiceTokenSigner {
    fn sign(&self, token: &AccessToken, lifetime: Duration) -> Result<String, SigningFailed> {
        let scopes: Vec<&str> = token.scopes.iter().map(|scope| scope.as_str()).collect();
        self.issuer
            .issue_service(token.client.as_str(), token.id.as_str(), &scopes, lifetime)
            .map_err(|_failed| SigningFailed)
    }
}

/// The state of the OAuth routes over `pool`; without a pool the token endpoint answers 503.
pub(super) fn state(
    pool: Option<PgPool>,
    config: &Config,
    issuer: &Arc<dyn AccessTokenIssuer>,
    clock: &Arc<dyn Clock>,
    ids: &Arc<dyn UuidGenerator>,
) -> OAuthState {
    OAuthState {
        token_endpoint: pool.map(|pool| token_endpoint(pool, config, issuer, clock, ids)),
    }
}

fn token_endpoint(
    pool: PgPool,
    config: &Config,
    issuer: &Arc<dyn AccessTokenIssuer>,
    clock: &Arc<dyn Clock>,
    ids: &Arc<dyn UuidGenerator>,
) -> Arc<TokenEndpoint> {
    let clients = Arc::new(ClientAuthenticator::new(
        Arc::new(PgClientRepository::new(pool.clone())),
        Arc::new(Sha256ClientSecrets::new()),
    ));
    let issuance = Arc::new(AccessTokenIssuance::new(
        Arc::new(PgAccessTokenRepository::new(pool, Arc::clone(clock))),
        Arc::new(ServiceTokenSigner {
            issuer: Arc::clone(issuer),
        }),
        Arc::clone(clock),
        Arc::clone(ids),
        AccessTokenSettings {
            lifetime: config.tokens.access_token_ttl,
            persist: config.auth.oauth_persist_access_token,
        },
    ));
    let handlers: Vec<Arc<dyn GrantHandler>> =
        vec![Arc::new(ClientCredentialsGrant::new(clients, issuance))];
    Arc::new(TokenEndpoint::new(handlers))
}

#[cfg(test)]
mod tests;
