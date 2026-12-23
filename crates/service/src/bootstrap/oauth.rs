//! The OAuth server of the service: the token endpoint over the OAuth tables, the secret hasher
//! and the RS256 issuer of the access tokens.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use oauth_application::authorize_endpoint::consent::{
    AuthorizationConsent, DeniedConsent, ImplicitConsent,
};
use oauth_application::authorize_endpoint::owner::OwnerDirectory;
use oauth_application::authorize_endpoint::{AuthorizeEndpoint, AuthorizePorts};
use oauth_application::grant::GrantHandler;
use oauth_application::grant::authorization_code::{
    AuthorizationCodeGrant, AuthorizationCodePorts,
};
use oauth_application::grant::client_credentials::ClientCredentialsGrant;
use oauth_application::grant::refresh_token::{RefreshTokenGrant, RefreshTokenPorts};
use oauth_application::http::OAuthState;
use oauth_application::token_endpoint::TokenEndpoint;
use oauth_application::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use oauth_application::token_endpoint::client::ClientAuthenticator;
use oauth_application::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use oauth_application::token_endpoint::sealer::{OpenFailed, PayloadSealer, Purpose, SealFailed};
use oauth_domain::repository::{
    AccessTokenRepository, AuthorizationCodeRepository, ClientRepository, CredentialsRevoker,
    RefreshTokenRepository,
};
use oauth_domain::token::AccessToken;
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::authorization_code::PgAuthorizationCodeRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::persistence::credentials_revoker::PgCredentialsRevoker;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use oauth_infrastructure::pkce::Sha256Challenges;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use serde_json::json;
use shared_domain::{Clock, UuidGenerator};
use shared_infrastructure::mail::PayloadCipher;
use sqlx::PgPool;
use user_domain::access_token::AccessTokenIssuer;
use user_domain::session::SessionStore;
use user_domain::user::UserRepository;
use user_infrastructure::persistence::PgUserRepository;

use super::Adapters;
use crate::config::Config;
use crate::oauth_resource_owner::{PrincipalResourceOwners, UserOwnerDirectory};
use crate::service_tokens::{OAuthServiceTokens, ServiceTokens};

/// Signs the access tokens of the OAuth server with the access-token issuer of the service, so
/// that the verifier of the service accepts them as tokens with the role `ROLE_SERVICE`.
#[derive(Debug)]
struct ServiceTokenSigner {
    issuer: Arc<dyn AccessTokenIssuer>,
    user_key: Option<EncodingKey>,
}

impl AccessTokenSigner for ServiceTokenSigner {
    fn sign(&self, token: &AccessToken, lifetime: Duration) -> Result<String, SigningFailed> {
        let scopes: Vec<&str> = token.scopes.iter().map(|scope| scope.as_str()).collect();
        match (&token.user_identifier, &self.user_key) {
            (None, _) => self
                .issuer
                .issue_service(token.client.as_str(), token.id.as_str(), &scopes, lifetime)
                .map_err(|_failed| SigningFailed),
            (Some(user), Some(key)) => sign_for_user(token, user, &scopes, lifetime, key),
            (Some(_), None) => Err(SigningFailed),
        }
    }
}

/// The access token of a user, in the shape of the League bundle: the subject is the user, the
/// audience the client and there is no role, so that it never passes for a service token.
fn sign_for_user(
    token: &AccessToken,
    user: &str,
    scopes: &[&str],
    lifetime: Duration,
    key: &EncodingKey,
) -> Result<String, SigningFailed> {
    let expiry = token
        .expiry
        .duration_since(UNIX_EPOCH)
        .ok()
        .as_ref()
        .map_or_default(Duration::as_secs);
    let issued_at = expiry.saturating_sub(lifetime.as_secs());
    let claims = json!({
        "aud": token.client.as_str(),
        "jti": token.id.as_str(),
        "iat": issued_at,
        "nbf": issued_at,
        "exp": expiry,
        "sub": user,
        "scopes": scopes,
    });
    jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, key)
        .ok()
        .ok_or(SigningFailed)
}

/// Seals the codes and the refresh tokens with the OAuth encryption key; the purpose is bound to
/// the sealed text, so that a refresh token is never taken for an authorization code.
#[derive(Debug)]
struct CipherSealer {
    cipher: PayloadCipher,
}

impl PayloadSealer for CipherSealer {
    fn seal(&self, purpose: Purpose, payload: &str) -> Result<String, SealFailed> {
        self.cipher
            .seal(payload.as_bytes(), purpose.label().as_bytes())
            .ok()
            .ok_or(SealFailed)
    }

    fn open(&self, purpose: Purpose, sealed: &str) -> Result<String, OpenFailed> {
        let plain = self
            .cipher
            .open(sealed, purpose.label().as_bytes())
            .ok()
            .ok_or(OpenFailed)?;
        String::from_utf8(plain).ok().ok_or(OpenFailed)
    }
}

/// What the OAuth routes need from the rest of the service.
pub(super) struct Dependencies<'a> {
    pub(super) pool: PgPool,
    pub(super) config: &'a Config,
    pub(super) issuer: &'a Arc<dyn AccessTokenIssuer>,
    pub(super) clock: &'a Arc<dyn Clock>,
    pub(super) ids: &'a Arc<dyn UuidGenerator>,
    pub(super) users: &'a Arc<dyn UserRepository>,
    pub(super) sessions: &'a Arc<dyn SessionStore>,
    /// Decides whether the signed-in user grants the access.
    pub(super) consent: Arc<dyn AuthorizationConsent>,
}

/// The state of the OAuth routes over the adapters.
pub(super) fn state_of(
    adapters: &Adapters,
    config: &Config,
    consent: Arc<dyn AuthorizationConsent>,
) -> OAuthState {
    state(&Dependencies {
        pool: adapters.pool.clone(),
        config,
        issuer: &adapters.access_tokens,
        clock: &adapters.clock,
        ids: &adapters.uuid_generator,
        users: &adapters.users,
        sessions: &adapters.sign_in.sessions,
        consent,
    })
}

/// The judge of the service tokens over the OAuth stores of the pool of the adapters.
pub(super) fn service_tokens(adapters: &Adapters) -> Arc<dyn ServiceTokens> {
    Arc::new(OAuthServiceTokens::new(
        Arc::new(PgAccessTokenRepository::new(
            adapters.pool.clone(),
            Arc::clone(&adapters.clock),
        )),
        Arc::new(PgClientRepository::new(adapters.pool.clone())),
    ))
}

/// The state of the OAuth routes over the pool.
pub(super) fn state(dependencies: &Dependencies<'_>) -> OAuthState {
    let resource_owners = Arc::new(PrincipalResourceOwners::new(
        Arc::clone(dependencies.users),
        Arc::clone(dependencies.sessions),
        Arc::clone(dependencies.clock),
        owner_directory(&dependencies.pool),
    ));
    let server = server(dependencies.pool.clone(), dependencies);
    OAuthState {
        token_endpoint: Some(server.0),
        authorize_endpoint: Some(server.1),
        resource_owners: Some(resource_owners),
    }
}

/// The consent of the configuration: there is no consent screen yet, so the endpoint refuses every
/// request unless `OAUTH_AUTHORIZE_IMPLICIT_CONSENT` makes the signed-in user who reaches it grant
/// the access.
pub(super) fn configured_consent(implicit: bool) -> Arc<dyn AuthorizationConsent> {
    if implicit {
        Arc::new(ImplicitConsent)
    } else {
        Arc::new(DeniedConsent)
    }
}

fn server(
    pool: PgPool,
    dependencies: &Dependencies<'_>,
) -> (Arc<TokenEndpoint>, Arc<AuthorizeEndpoint>) {
    let config = dependencies.config;
    let clock = dependencies.clock;
    let registry: Arc<dyn ClientRepository> = Arc::new(PgClientRepository::new(pool.clone()));
    let codes: Arc<dyn AuthorizationCodeRepository> = Arc::new(PgAuthorizationCodeRepository::new(
        pool.clone(),
        Arc::clone(clock),
    ));
    let sealer: Arc<dyn PayloadSealer> = Arc::new(CipherSealer {
        cipher: PayloadCipher::new(config.auth.oauth_encryption_key.expose()),
    });
    let authorize = AuthorizeEndpoint::new(
        AuthorizePorts {
            clients: Arc::clone(&registry),
            codes: Arc::clone(&codes),
            sealer: Arc::clone(&sealer),
            consent: Arc::clone(&dependencies.consent),
            clock: Arc::clone(clock),
            ids: Arc::clone(dependencies.ids),
        },
        config.tokens.auth_code_ttl,
    );
    let token_endpoint = token_endpoint(pool, dependencies, registry, codes, sealer);
    (token_endpoint, Arc::new(authorize))
}

/// What the grants of the token endpoint share: client authentication, the stores of the tokens
/// and the issuance of the access tokens and of the refresh tokens.
struct Issuers {
    clients: Arc<ClientAuthenticator>,
    access_store: Arc<dyn AccessTokenRepository>,
    refresh_store: Arc<dyn RefreshTokenRepository>,
    access_tokens: Arc<AccessTokenIssuance>,
    refresh_tokens: Arc<RefreshTokenIssuance>,
    credentials: Arc<dyn CredentialsRevoker>,
}

fn issuers(
    pool: PgPool,
    dependencies: &Dependencies<'_>,
    registry: Arc<dyn ClientRepository>,
    sealer: &Arc<dyn PayloadSealer>,
) -> Issuers {
    let config = dependencies.config;
    let clock = dependencies.clock;
    let ids = dependencies.ids;
    let access_store: Arc<dyn AccessTokenRepository> = Arc::new(PgAccessTokenRepository::new(
        pool.clone(),
        Arc::clone(clock),
    ));
    let credentials: Arc<dyn CredentialsRevoker> =
        Arc::new(PgCredentialsRevoker::new(pool.clone()));
    let refresh_store: Arc<dyn RefreshTokenRepository> =
        Arc::new(PgRefreshTokenRepository::new(pool, Arc::clone(clock)));
    let access_tokens = Arc::new(AccessTokenIssuance::new(
        Arc::clone(&access_store),
        Arc::new(ServiceTokenSigner {
            issuer: Arc::clone(dependencies.issuer),
            user_key: user_key(&config.auth.oauth_private_key_file),
        }),
        Arc::clone(clock),
        Arc::clone(ids),
        AccessTokenSettings {
            lifetime: config.tokens.access_token_ttl,
            persist: config.auth.oauth_persist_access_token,
        },
    ));
    let refresh_tokens = Arc::new(RefreshTokenIssuance::new(
        Arc::clone(&refresh_store),
        Arc::clone(sealer),
        Arc::clone(clock),
        Arc::clone(ids),
        config.tokens.refresh_token_ttl,
    ));
    Issuers {
        clients: Arc::new(ClientAuthenticator::new(
            registry,
            Arc::new(Sha256ClientSecrets::new()),
        )),
        access_store,
        refresh_store,
        access_tokens,
        refresh_tokens,
        credentials,
    }
}

/// The accounts of the resource owners, read from the database and never from a cache.
fn owner_directory(pool: &PgPool) -> Arc<dyn OwnerDirectory> {
    Arc::new(UserOwnerDirectory::new(Arc::new(PgUserRepository::new(
        pool.clone(),
    ))))
}

fn token_endpoint(
    pool: PgPool,
    dependencies: &Dependencies<'_>,
    registry: Arc<dyn ClientRepository>,
    codes: Arc<dyn AuthorizationCodeRepository>,
    sealer: Arc<dyn PayloadSealer>,
) -> Arc<TokenEndpoint> {
    let clock = dependencies.clock;
    let owners = owner_directory(&pool);
    let issuers = issuers(pool, dependencies, registry, &sealer);
    let authorization_code = AuthorizationCodeGrant::new(AuthorizationCodePorts {
        clients: Arc::clone(&issuers.clients),
        codes,
        credentials: Arc::clone(&issuers.credentials),
        owners: Arc::clone(&owners),
        sealer: Arc::clone(&sealer),
        access_tokens: Arc::clone(&issuers.access_tokens),
        refresh_tokens: Arc::clone(&issuers.refresh_tokens),
        clock: Arc::clone(clock),
        challenges: Arc::new(Sha256Challenges::new()),
    });
    let refresh_token = RefreshTokenGrant::new(RefreshTokenPorts {
        clients: Arc::clone(&issuers.clients),
        sealer,
        refresh_tokens: issuers.refresh_store,
        access_token_store: issuers.access_store,
        owners,
        credentials: issuers.credentials,
        access_tokens: Arc::clone(&issuers.access_tokens),
        issuance: issuers.refresh_tokens,
        clock: Arc::clone(clock),
    });
    let handlers: Vec<Arc<dyn GrantHandler>> = vec![
        Arc::new(ClientCredentialsGrant::new(
            issuers.clients,
            issuers.access_tokens,
        )),
        Arc::new(authorization_code),
        Arc::new(refresh_token),
    ];
    Arc::new(TokenEndpoint::new(handlers))
}

/// The signing key of the user tokens, or `None` when the key file is not a readable PEM RSA
/// key; the grants that need it then answer 500, the others keep working.
fn user_key(path: &str) -> Option<EncodingKey> {
    let pem = std::fs::read(path).ok()?;
    EncodingKey::from_rsa_pem(&pem).ok()
}

#[cfg(test)]
mod tests;
