//! Concurrent presentations of one refresh token, over PostgreSQL: whichever request wins the
//! rotation, no refresh token and no access token of the user at the client stays usable.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::oauth_overlap::{
    Ending, Gate, HeldDeletion, HeldIssuance, HeldReset, answered_or_blocked,
};
use oauth_application::authorize_endpoint::owner::{
    Account, OwnerDirectory, OwnerDirectoryUnavailable,
};
use oauth_application::grant::GrantHandler as _;
use oauth_application::grant::refresh_token::{RefreshTokenGrant, RefreshTokenPorts};
use oauth_application::token_endpoint::access_token::{
    AccessTokenIssuance, AccessTokenSettings, AccessTokenSigner, SigningFailed,
};
use oauth_application::token_endpoint::client::ClientAuthenticator;
use oauth_application::token_endpoint::refresh_token_issuance::{Holder, RefreshTokenIssuance};
use oauth_application::token_endpoint::sealer::{OpenFailed, PayloadSealer, Purpose, SealFailed};
use oauth_application::token_endpoint::{TokenError, TokenRequest};
use oauth_domain::client::{Client, ClientId};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository as _;
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_domain::token::AccessToken;
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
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

const USER: &str = "ann@example.com";
/// `ClientCredId:ClientCredSecret`.
const BASIC: &str = "Basic Q2xpZW50Q3JlZElkOkNsaWVudENyZWRTZWNyZXQ=";
const PRESENTATIONS: usize = 4;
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
struct Present;

#[async_trait::async_trait]
impl OwnerDirectory for Present {
    async fn account(
        &self,
        _identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        Ok(Some(Account {
            id: "account-1".to_owned(),
            credentials_epoch: 0,
        }))
    }

    async fn settled_account(
        &self,
        identifier: &str,
    ) -> Result<Option<Account>, OwnerDirectoryUnavailable> {
        self.account(identifier).await
    }
}

struct Rig {
    grant: Arc<RefreshTokenGrant>,
    access: Arc<AccessTokenIssuance>,
    refresh: Arc<RefreshTokenIssuance>,
    client: Client,
}

async fn rig(
    pool: &PgPool,
    owners: Arc<dyn OwnerDirectory>,
    issuing: &Arc<Gate>,
) -> Result<Rig, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(500_000))
            .ok_or("the instant of the clock")?,
    ));
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let client = Client::new(
        ClientId::parse("ClientCredId")?,
        "Race".to_owned(),
        Some(Sha256ClientSecrets::new().hash("ClientCredSecret")),
    )
    .with_grants(Grant::ALL.to_vec());
    let clients = Arc::new(PgClientRepository::new(pool.clone()));
    clients.save(&client).await?;
    let access_store = Arc::new(PgAccessTokenRepository::new(
        pool.clone(),
        Arc::clone(&clock),
    ));
    let refresh_store = Arc::new(PgRefreshTokenRepository::new(
        pool.clone(),
        Arc::clone(&clock),
    ));
    let sealer: Arc<dyn PayloadSealer> = Arc::new(Sealer);
    let access = Arc::new(AccessTokenIssuance::new(
        Arc::new(HeldIssuance {
            inner: Arc::clone(&access_store),
            held: Arc::clone(issuing),
        }),
        Arc::new(Signer),
        Arc::clone(&clock),
        Arc::<SequenceUuidGenerator>::clone(&ids),
        AccessTokenSettings {
            lifetime: Duration::from_hours(1),
            persist: true,
        },
    ));
    let refresh = Arc::new(RefreshTokenIssuance::new(
        Arc::<PgRefreshTokenRepository>::clone(&refresh_store),
        Arc::clone(&sealer),
        Arc::clone(&clock),
        ids,
        Duration::from_hours(24),
    ));
    let grant = Arc::new(RefreshTokenGrant::new(RefreshTokenPorts {
        clients: Arc::new(ClientAuthenticator::new(
            clients,
            Arc::new(Sha256ClientSecrets::new()),
        )),
        sealer,
        refresh_tokens: refresh_store,
        access_token_store: access_store,
        credentials: Arc::new(PgCredentialsRevoker::new(pool.clone())),
        owners,
        access_tokens: Arc::clone(&access),
        issuance: Arc::clone(&refresh),
        clock,
    }));
    Ok(Rig {
        grant,
        access,
        refresh,
        client,
    })
}

async fn active(pool: &PgPool, refresh: bool) -> Result<i64, sqlx::Error> {
    let statement = if refresh {
        "SELECT count(*) FROM oauth2_refresh_tokens WHERE revoked = FALSE \
         AND user_identifier = $1 AND client = 'ClientCredId'"
    } else {
        "SELECT count(*) FROM oauth2_access_tokens WHERE revoked = FALSE \
         AND user_identifier = $1 AND client = 'ClientCredId'"
    };
    sqlx::query_scalar(statement)
        .bind(USER)
        .fetch_one(pool)
        .await
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn concurrent_presentations_leave_no_active_token_of_the_family(pool: PgPool) {
    let rig = rig(&pool, Arc::new(Present), &Arc::default())
        .await
        .unwrap();
    for _ in 0..ROUNDS {
        let scopes = vec![Scope::Email];
        let access = rig
            .access
            .issue(&rig.client, Some(USER.to_owned()), scopes.clone())
            .await
            .unwrap();
        let sealed = rig
            .refresh
            .issue(
                &rig.client,
                &access,
                Holder {
                    user: Some(USER),
                    account: None,
                    scopes: &scopes,
                    code: None,
                },
            )
            .await
            .unwrap()
            .sealed;
        let body = json!({"grant_type": "refresh_token", "refresh_token": sealed}).to_string();
        let tasks: Vec<_> = (0..PRESENTATIONS)
            .map(|_| {
                let grant = Arc::clone(&rig.grant);
                let body = body.clone();
                tokio::spawn(async move {
                    grant
                        .respond(&TokenRequest::parse(
                            Some("application/json"),
                            body.as_bytes(),
                            Some(BASIC),
                        ))
                        .await
                        .is_ok()
                })
            })
            .collect();
        let mut served = 0_usize;
        for task in tasks {
            served = served.saturating_add(usize::from(task.await.unwrap()));
        }

        assert!(served <= 1, "the token was served {served} times");
        assert_eq!(active(&pool, true).await.unwrap(), 0);
        assert_eq!(active(&pool, false).await.unwrap(), 0);
    }
}

/// The sealed refresh token of a fresh pair of the user.
async fn sealed_pair(rig: &Rig) -> String {
    sealed_pair_of(rig, USER).await
}

/// The sealed refresh token of a fresh pair of `address`.
async fn sealed_pair_of(rig: &Rig, address: &str) -> String {
    let scopes = vec![Scope::Email];
    let access = rig
        .access
        .issue(&rig.client, Some(address.to_owned()), scopes.clone())
        .await
        .unwrap();
    rig.refresh
        .issue(
            &rig.client,
            &access,
            Holder {
                user: Some(address),
                account: None,
                scopes: &scopes,
                code: None,
            },
        )
        .await
        .unwrap()
        .sealed
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_overlaps_an_account_deletion_leaves_no_active_token(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let owner = User::restore(record("00000000-0000-4000-8000-000000000001", USER));
    users.save(&owner).await.unwrap();
    let issuing = Arc::new(Gate::default());
    let rig = rig(
        &pool,
        Arc::new(UserOwnerDirectory::new(Arc::new(users))),
        &issuing,
    )
    .await
    .unwrap();
    let sealed = sealed_pair(&rig).await;
    let body = json!({"grant_type": "refresh_token", "refresh_token": sealed}).to_string();

    // The refresh spends its token and stops before it stores the new pair.
    issuing.arm();
    let grant = Arc::clone(&rig.grant);
    let refreshing = tokio::spawn(async move {
        grant
            .respond(&TokenRequest::parse(
                Some("application/json"),
                body.as_bytes(),
                Some(BASIC),
            ))
            .await
            .is_ok()
    });
    issuing.reached.notified().await;

    let deletion = HeldDeletion::start(&pool, owner).await;

    issuing.released.notify_one();
    answered_or_blocked(&pool, &refreshing).await;
    deletion.commit().await;

    assert!(!refreshing.await.unwrap(), "the refresh was served");
    assert_eq!(active(&pool, true).await.unwrap(), 0);
    assert_eq!(active(&pool, false).await.unwrap(), 0);
}

/// A refresh that is held before it stores its pair while `change` commits.
async fn a_refresh_overlapping(pool: PgPool, change: Ending) {
    let users = PgUserRepository::new(pool.clone());
    let owner = User::restore(record("00000000-0000-4000-8000-000000000001", USER));
    users.save(&owner).await.unwrap();
    let issuing = Arc::new(Gate::default());
    let rig = rig(
        &pool,
        Arc::new(UserOwnerDirectory::new(Arc::new(users))),
        &issuing,
    )
    .await
    .unwrap();
    let sealed = sealed_pair(&rig).await;
    let body = json!({"grant_type": "refresh_token", "refresh_token": sealed}).to_string();
    issuing.arm();
    let grant = Arc::clone(&rig.grant);
    let refreshing = tokio::spawn(async move { present(&grant, &body).await });
    issuing.reached.notified().await;

    change.apply(&pool, &owner).await;
    issuing.released.notify_one();

    let served = refreshing.await.unwrap();
    assert_eq!(
        (
            active(&pool, false).await.unwrap(),
            active(&pool, true).await.unwrap(),
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

async fn present(grant: &RefreshTokenGrant, body: &str) -> bool {
    grant
        .respond(&TokenRequest::parse(
            Some("application/json"),
            body.as_bytes(),
            Some(BASIC),
        ))
        .await
        .is_ok()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_overlaps_a_sign_out_of_all_sessions_leaves_no_token(pool: PgPool) {
    a_refresh_overlapping(pool, Ending::SignOutAll).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_overlaps_a_password_change_leaves_no_token(pool: PgPool) {
    a_refresh_overlapping(pool, Ending::PasswordChange).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_overlaps_an_email_change_leaves_no_token(pool: PgPool) {
    a_refresh_overlapping(pool, Ending::EmailChange).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_overlaps_a_password_reset_leaves_no_token(pool: PgPool) {
    a_refresh_overlapping(pool, Ending::PasswordReset).await;
}

/// The state of the refresh when a password reset has revoked and not committed.
#[derive(Debug, Clone, Copy)]
enum Reached {
    /// The old token is spent; the new pair is stored and checked during the reset.
    Claimed,
    /// Nothing yet: the account reads as before the reset and the token is still usable.
    Nothing,
}

async fn a_refresh_during_an_open_reset(pool: PgPool, reached: Reached) {
    let users = PgUserRepository::new(pool.clone());
    let owner = User::restore(record("00000000-0000-4000-8000-000000000001", USER));
    users.save(&owner).await.unwrap();
    let issuing = Arc::new(Gate::default());
    let rig = rig(
        &pool,
        Arc::new(UserOwnerDirectory::new(Arc::new(users))),
        &issuing,
    )
    .await
    .unwrap();
    let body = json!({"grant_type": "refresh_token", "refresh_token": sealed_pair(&rig).await})
        .to_string();
    let grant = Arc::clone(&rig.grant);
    let start = move || tokio::spawn(async move { present(&grant, &body).await });

    let (refreshing, reset) = match reached {
        Reached::Claimed => {
            issuing.arm();
            let refreshing = start();
            issuing.reached.notified().await;
            let reset = HeldReset::start(&pool, owner).await;
            issuing.released.notify_one();
            (refreshing, reset)
        }
        Reached::Nothing => {
            let reset = HeldReset::start(&pool, owner).await;
            (start(), reset)
        }
    };
    answered_or_blocked(&pool, &refreshing).await;
    reset.commit().await;

    let served = refreshing.await.unwrap();
    assert_eq!(
        (
            active(&pool, false).await.unwrap(),
            active(&pool, true).await.unwrap(),
            served
        ),
        (0, 0, false),
        "live access tokens, live refresh tokens, served"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_checked_during_an_open_password_reset_leaves_no_token(pool: PgPool) {
    a_refresh_during_an_open_reset(pool, Reached::Claimed).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_that_starts_during_an_open_password_reset_leaves_no_token(pool: PgPool) {
    a_refresh_during_an_open_reset(pool, Reached::Nothing).await;
}

/// The grant over the stored accounts, for the rounds of the stress test.
pub(crate) struct Real(Rig);

pub(crate) async fn real_rig(pool: &PgPool) -> Real {
    let owners = Arc::new(UserOwnerDirectory::new(Arc::new(PgUserRepository::new(
        pool.clone(),
    ))));
    Real(rig(pool, owners, &Arc::default()).await.unwrap())
}

impl Real {
    /// The request that redeems the refresh token of a fresh pair of `address`.
    pub(crate) async fn body_of_a_pair(&self, address: &str) -> String {
        let sealed = sealed_pair_of(&self.0, address).await;
        json!({"grant_type": "refresh_token", "refresh_token": sealed}).to_string()
    }

    /// Presents `body` in a task that answers whether the store was unavailable.
    pub(crate) fn present_later(&self, body: String) -> tokio::task::JoinHandle<bool> {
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
