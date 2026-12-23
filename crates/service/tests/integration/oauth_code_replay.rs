//! A second redemption of an authorization code, over PostgreSQL: whatever the order of concurrent
//! redemptions, at most one is served and no token issued from the code stays usable (RFC 6749
//! section 4.1.2, RFC 9700 section 4.5). An exchange that overlaps the deletion of the account of
//! the code leaves no usable token either.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_application::authorize_endpoint::consent::ImplicitConsent;
use oauth_application::authorize_endpoint::owner::{OwnerDirectory as _, ResourceOwner};
use oauth_application::authorize_endpoint::{AuthorizeEndpoint, AuthorizePorts};
use oauth_application::grant::GrantHandler as _;
use oauth_application::grant::authorization_code::{
    AuthorizationCodeGrant, AuthorizationCodePorts,
};
use oauth_application::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use oauth_application::token_endpoint::client::ClientAuthenticator;
use oauth_application::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use oauth_application::token_endpoint::sealer::{OpenFailed, PayloadSealer, Purpose, SealFailed};
use oauth_application::token_endpoint::{OAuthError, TokenError, TokenRequest};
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
use service::oauth_resource_owner::UserOwnerDirectory;
use shared_domain::Clock;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::record;
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::persistence::PgUserRepository;

use crate::oauth_overlap::{
    Ending, Gate, HeldDeletion, HeldIssuance, HeldReset, answered_or_blocked,
};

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

/// The rig over a saved account of `USER`.
async fn rig(pool: &PgPool) -> Rig {
    saved_owner(pool).await;
    held_rig(pool, &Arc::default()).await
}

/// The rig whose first issuance waits at `issuing` once it is armed.
async fn held_rig(pool: &PgPool, issuing: &Arc<Gate>) -> Rig {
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
        owners: Arc::new(UserOwnerDirectory::new(Arc::new(PgUserRepository::new(
            pool.clone(),
        )))),
        sealer: Arc::clone(&sealer),
        access_tokens: Arc::new(AccessTokenIssuance::new(
            Arc::new(HeldIssuance {
                inner: Arc::new(PgAccessTokenRepository::new(
                    pool.clone(),
                    Arc::clone(&clock),
                )),
                held: Arc::clone(issuing),
            }),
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
    issue_code_to(rig, id, USER).await
}

/// Stores the code `id` of `user` and returns the request that redeems it.
async fn issue_code_to(rig: &Rig, id: &str, user: &str) -> String {
    let expiry = rig.now.checked_add(Duration::from_mins(10)).unwrap();
    rig.codes
        .save(&AuthorizationCode::new(
            TokenId::parse(id).unwrap(),
            expiry,
            ClientId::parse("ClientCredId").unwrap(),
            Some(user.to_owned()),
            vec![Scope::Email],
        ))
        .await
        .unwrap();
    let payload = json!({
        "client_id": "ClientCredId",
        "redirect_uri": REDIRECT,
        "auth_code_id": id,
        "scopes": ["email"],
        "user_id": user,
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

async fn saved_owner(pool: &PgPool) -> User {
    let owner = User::restore(record("00000000-0000-4000-8000-000000000001", USER));
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    owner
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_that_overlaps_an_account_deletion_leaves_no_active_token(pool: PgPool) {
    let owner = saved_owner(&pool).await;
    let issuing = Arc::new(Gate::default());
    let rig = held_rig(&pool, &issuing).await;
    let body = issue_code(&rig, "code-1").await;

    // The exchange claims its code and stops before it stores the tokens.
    issuing.arm();
    let grant = Arc::clone(&rig.grant);
    let exchanging = tokio::spawn(async move { redeem(&grant, &body).await });
    issuing.reached.notified().await;
    let deletion = HeldDeletion::start(&pool, owner).await;

    issuing.released.notify_one();
    answered_or_blocked(&pool, &exchanging).await;
    deletion.commit().await;

    let served = exchanging.await.unwrap();
    assert_eq!(
        (
            active(&pool, true).await,
            active(&pool, false).await,
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

/// Asks the authorization endpoint, as `USER`, for `response_type`.
async fn authorize(pool: &PgPool, rig: &Rig, response_type: &str) -> Result<String, TokenError> {
    authorize_as(
        pool,
        rig,
        response_type,
        ResourceOwner::new(USER.to_owned()),
    )
    .await
}

/// Asks the authorization endpoint, as `owner`, for `response_type`.
async fn authorize_as(
    pool: &PgPool,
    rig: &Rig,
    response_type: &str,
    owner: ResourceOwner,
) -> Result<String, TokenError> {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(rig.now));
    let endpoint = AuthorizeEndpoint::new(
        AuthorizePorts {
            clients: Arc::new(PgClientRepository::new(pool.clone())),
            codes: Arc::new(rig.codes.clone()),
            sealer: Arc::new(Sealer),
            consent: Arc::new(ImplicitConsent),
            clock,
            ids: Arc::new(SequenceUuidGenerator::starting_at(1000)),
        },
        Duration::from_mins(10),
    );
    let query = format!(
        "response_type={response_type}&client_id=ClientCredId&redirect_uri={REDIRECT}&scope=email"
    );
    endpoint
        .authorize(&TokenRequest::parse(None, query.as_bytes(), None), &owner)
        .await
}

/// A deletion does not stop the authorization endpoint: a code that it stores meanwhile survives
/// the commit, and the exchange is what refuses it. The implicit grant, which would hand out a
/// token here, is not served.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_code_authorized_during_an_account_deletion_is_refused_at_the_exchange(pool: PgPool) {
    let owner = saved_owner(&pool).await;
    let rig = held_rig(&pool, &Arc::default()).await;
    let deletion = HeldDeletion::start(&pool, owner).await;

    let implicit = authorize(&pool, &rig, "token").await;
    let location = authorize(&pool, &rig, "code").await.unwrap();
    deletion.commit().await;

    assert_eq!(implicit, Err(OAuthError::unsupported_grant_type().into()));
    let (_, code) = location.split_once("code=").unwrap();
    let code = code.split('&').next().unwrap();
    let survived: bool = sqlx::query_scalar("SELECT NOT revoked FROM oauth2_authorization_codes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(survived, "the code was stored after the revocation ran");
    let body =
        format!("grant_type=authorization_code&code={code}&redirect_uri=https%3A%2F%2Fexample.com");
    let served = rig
        .grant
        .respond(&TokenRequest::parse(None, body.as_bytes(), Some(BASIC)))
        .await
        .is_ok();
    assert_eq!(
        (
            active(&pool, true).await,
            active(&pool, false).await,
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

/// An exchange that is held before it stores its pair while `change` commits.
async fn an_exchange_overlapping(pool: PgPool, change: Ending) {
    let owner = saved_owner(&pool).await;
    let issuing = Arc::new(Gate::default());
    let rig = held_rig(&pool, &issuing).await;
    let body = issue_code(&rig, "code-1").await;
    issuing.arm();
    let grant = Arc::clone(&rig.grant);
    let exchanging = tokio::spawn(async move { redeem(&grant, &body).await });
    issuing.reached.notified().await;

    change.apply(&pool, &owner).await;
    issuing.released.notify_one();

    let served = exchanging.await.unwrap();
    assert_eq!(
        (
            active(&pool, true).await,
            active(&pool, false).await,
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_that_overlaps_a_sign_out_of_all_sessions_leaves_no_token(pool: PgPool) {
    an_exchange_overlapping(pool, Ending::SignOutAll).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_that_overlaps_a_password_change_leaves_no_token(pool: PgPool) {
    an_exchange_overlapping(pool, Ending::PasswordChange).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_that_overlaps_an_email_change_leaves_no_token(pool: PgPool) {
    an_exchange_overlapping(pool, Ending::EmailChange).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_that_overlaps_a_password_reset_leaves_no_token(pool: PgPool) {
    an_exchange_overlapping(pool, Ending::PasswordReset).await;
}

/// A password reset that has revoked and not committed: the exchange reads the account as before,
/// so it is the check after its tokens are stored, or the claim of the code, that waits.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_exchange_checked_during_an_open_password_reset_leaves_no_token(pool: PgPool) {
    let owner = saved_owner(&pool).await;
    let issuing = Arc::new(Gate::default());
    let rig = held_rig(&pool, &issuing).await;
    let body = issue_code(&rig, "code-1").await;
    issuing.arm();
    let grant = Arc::clone(&rig.grant);
    let exchanging = tokio::spawn(async move { redeem(&grant, &body).await });
    issuing.reached.notified().await;
    let reset = HeldReset::start(&pool, owner).await;

    issuing.released.notify_one();
    answered_or_blocked(&pool, &exchanging).await;
    reset.commit().await;

    let served = exchanging.await.unwrap();
    assert_eq!(
        (
            active(&pool, true).await,
            active(&pool, false).await,
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

/// The authorization endpoint can store a code after a sign-out of every session committed, for a
/// request that it authenticated before: the code names the state of the account that the sign-out
/// ended.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_code_authorized_across_a_sign_out_of_all_sessions_is_refused(pool: PgPool) {
    let owner = saved_owner(&pool).await;
    let rig = held_rig(&pool, &Arc::default()).await;
    let accounts = UserOwnerDirectory::new(Arc::new(PgUserRepository::new(pool.clone())));
    let authenticated = accounts.account(USER).await.unwrap().unwrap();

    Ending::SignOutAll.apply(&pool, &owner).await;
    let owner = ResourceOwner::new(USER.to_owned()).with_account(authenticated);
    let location = authorize_as(&pool, &rig, "code", owner).await.unwrap();

    let (_, code) = location.split_once("code=").unwrap();
    let code = code.split('&').next().unwrap();
    let body =
        format!("grant_type=authorization_code&code={code}&redirect_uri=https%3A%2F%2Fexample.com");
    let served = rig
        .grant
        .respond(&TokenRequest::parse(None, body.as_bytes(), Some(BASIC)))
        .await
        .is_ok();
    assert_eq!(
        (
            active(&pool, true).await,
            active(&pool, false).await,
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

/// The grant over the stored accounts, for the rounds of the stress test.
pub(crate) struct Real(Rig);

pub(crate) async fn real_rig(pool: &PgPool) -> Real {
    Real(held_rig(pool, &Arc::default()).await)
}

impl Real {
    /// The request that redeems the stored code `id` of `address`.
    pub(crate) async fn body_of_a_code(&self, id: &str, address: &str) -> String {
        issue_code_to(&self.0, id, address).await
    }

    /// Redeems `body` in a task that answers whether the store was unavailable.
    pub(crate) fn exchange_later(&self, body: String) -> tokio::task::JoinHandle<bool> {
        let grant = Arc::clone(&self.0.grant);
        tokio::spawn(async move {
            let answer = grant
                .respond(&TokenRequest::parse(
                    Some("application/json"),
                    body.as_bytes(),
                    Some(BASIC),
                ))
                .await;
            matches!(answer, Err(TokenError::Unavailable))
        })
    }
}
