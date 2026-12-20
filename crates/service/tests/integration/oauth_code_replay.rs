//! A second redemption of an authorization code, over PostgreSQL: whatever the order of concurrent
//! redemptions, at most one is served and no token issued from the code stays usable (RFC 6749
//! section 4.1.2, RFC 9700 section 4.5).

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_application::grant::GrantHandler as _;
use oauth_application::grant::authorization_code::{
    AuthorizationCodeGrant, AuthorizationCodePorts,
};
use oauth_application::token_endpoint::TokenRequest;
use oauth_application::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use oauth_application::token_endpoint::client::ClientAuthenticator;
use oauth_application::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use oauth_application::token_endpoint::sealer::{OpenFailed, PayloadSealer, Purpose, SealFailed};
use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::code::AuthorizationCode;
use oauth_domain::grant::Grant;
use oauth_domain::pkce::ChallengeDigest;
use oauth_domain::repository::{AuthorizationCodeRepository as _, ClientRepository as _};
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_domain::token::{AccessToken, TokenId};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::authorization_code::PgAuthorizationCodeRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::persistence::credentials_revoker::PgCredentialsRevoker;
use oauth_infrastructure::persistence::refresh_token::PgRefreshTokenRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use serde_json::json;
use shared_domain::Clock;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;

const USER: &str = "ann@example.com";
/// `ClientCredId:ClientCredSecret`.
const BASIC: &str = "Basic Q2xpZW50Q3JlZElkOkNsaWVudENyZWRTZWNyZXQ=";
const REDIRECT: &str = "https://example.com";
const REDEMPTIONS: usize = 4;
const ROUNDS: usize = 5;

#[derive(Debug)]
struct Signer;

impl AccessTokenSigner for Signer {
    fn sign(&self, token: &AccessToken, _lifetime: Duration) -> Result<String, SigningFailed> {
        Ok(format!("signed:{}", token.id))
    }
}

#[derive(Debug)]
struct Sealer;

impl PayloadSealer for Sealer {
    fn seal(&self, purpose: Purpose, payload: &str) -> Result<String, SealFailed> {
        Ok(format!("{}~{payload}", purpose.label()))
    }

    fn open(&self, purpose: Purpose, sealed: &str) -> Result<String, OpenFailed> {
        sealed
            .strip_prefix(&format!("{}~", purpose.label()))
            .map(str::to_owned)
            .ok_or(OpenFailed)
    }
}

#[derive(Debug)]
struct NoChallenge;

impl ChallengeDigest for NoChallenge {
    fn s256(&self, verifier: &str) -> String {
        verifier.to_owned()
    }

    fn equal(&self, left: &str, right: &str) -> bool {
        left == right
    }
}

struct Rig {
    grant: Arc<AuthorizationCodeGrant>,
    codes: PgAuthorizationCodeRepository,
    now: SystemTime,
}

async fn rig(pool: &PgPool) -> Rig {
    let now = UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap();
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(now));
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let clients = Arc::new(PgClientRepository::new(pool.clone()));
    clients
        .save(
            &Client::new(
                ClientId::parse("ClientCredId").unwrap(),
                "Replay".to_owned(),
                Some(Sha256ClientSecrets::new().hash("ClientCredSecret")),
            )
            .with_redirect_uris(vec![RedirectUri::parse(REDIRECT).unwrap()])
            .with_grants(Grant::ALL.to_vec()),
        )
        .await
        .unwrap();
    let codes = PgAuthorizationCodeRepository::new(pool.clone(), Arc::clone(&clock));
    let sealer: Arc<dyn PayloadSealer> = Arc::new(Sealer);
    let grant = Arc::new(AuthorizationCodeGrant::new(AuthorizationCodePorts {
        clients: Arc::new(ClientAuthenticator::new(
            clients,
            Arc::new(Sha256ClientSecrets::new()),
        )),
        codes: Arc::new(codes.clone()),
        credentials: Arc::new(PgCredentialsRevoker::new(pool.clone())),
        sealer: Arc::clone(&sealer),
        access_tokens: Arc::new(AccessTokenIssuance::new(
            Arc::new(PgAccessTokenRepository::new(
                pool.clone(),
                Arc::clone(&clock),
            )),
            Arc::new(Signer),
            Arc::clone(&clock),
            Arc::<SequenceUuidGenerator>::clone(&ids),
            AccessTokenSettings {
                lifetime: Duration::from_hours(1),
                persist: true,
            },
        )),
        refresh_tokens: Arc::new(RefreshTokenIssuance::new(
            Arc::new(PgRefreshTokenRepository::new(
                pool.clone(),
                Arc::clone(&clock),
            )),
            sealer,
            Arc::clone(&clock),
            ids,
            Duration::from_hours(24),
        )),
        clock,
        challenges: Arc::new(NoChallenge),
    }));
    Rig { grant, codes, now }
}

/// Stores the code `id` and returns the request that redeems it.
async fn issue_code(rig: &Rig, id: &str) -> String {
    let expiry = rig.now.checked_add(Duration::from_mins(10)).unwrap();
    rig.codes
        .save(&AuthorizationCode::new(
            TokenId::parse(id).unwrap(),
            expiry,
            ClientId::parse("ClientCredId").unwrap(),
            Some(USER.to_owned()),
            vec![Scope::Email],
        ))
        .await
        .unwrap();
    let payload = json!({
        "client_id": "ClientCredId",
        "redirect_uri": REDIRECT,
        "auth_code_id": id,
        "scopes": ["email"],
        "user_id": USER,
        "expire_time": expiry.duration_since(UNIX_EPOCH).unwrap().as_secs(),
        "code_challenge": null,
        "code_challenge_method": null,
    });
    let sealed = format!("oauth-authorization-code~{payload}");
    json!({"grant_type": "authorization_code", "code": sealed, "redirect_uri": REDIRECT})
        .to_string()
}

async fn redeem(grant: &AuthorizationCodeGrant, body: &str) -> bool {
    grant
        .respond(&TokenRequest::parse(
            Some("application/json"),
            body.as_bytes(),
            Some(BASIC),
        ))
        .await
        .is_ok()
}

async fn active(pool: &PgPool, access: bool) -> i64 {
    let statement = if access {
        "SELECT count(*) FROM oauth2_access_tokens WHERE revoked = FALSE"
    } else {
        "SELECT count(*) FROM oauth2_refresh_tokens WHERE revoked = FALSE"
    };
    sqlx::query_scalar(statement).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_redemption_revokes_what_the_first_issued(pool: PgPool) {
    let rig = rig(&pool).await;
    let body = issue_code(&rig, "code-1").await;
    assert!(redeem(&rig.grant, &body).await);
    assert_eq!(active(&pool, true).await, 1);
    assert_eq!(active(&pool, false).await, 1);

    assert!(!redeem(&rig.grant, &body).await);

    assert_eq!(active(&pool, true).await, 0);
    assert_eq!(active(&pool, false).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn concurrent_redemptions_serve_one_and_leave_no_active_token(pool: PgPool) {
    let rig = rig(&pool).await;
    for round in 0..ROUNDS {
        let body = issue_code(&rig, &format!("code-{round}")).await;
        let tasks: Vec<_> = (0..REDEMPTIONS)
            .map(|_| {
                let grant = Arc::clone(&rig.grant);
                let body = body.clone();
                tokio::spawn(async move { redeem(&grant, &body).await })
            })
            .collect();
        let mut served = 0_usize;
        for task in tasks {
            served = served.saturating_add(usize::from(task.await.unwrap()));
        }

        assert!(served <= 1, "the code was served {served} times");
        assert_eq!(active(&pool, true).await, 0);
        assert_eq!(active(&pool, false).await, 0);
    }
}
