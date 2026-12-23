//! A request that read the account before a password reset committed, through the HTTP router over
//! PostgreSQL. The test holds the row of the account locked while the request runs up to its write,
//! makes the change that a reset makes, and commits: the request is then refused and writes nothing
//! over the change.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use service::social_reset::SocialIdentitiesReset;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Postgres, Transaction};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::kv::FakeKeyValueStore;
use test_support::users::record;
use totp_rs::{Builder, Secret};
use user_domain::passkey::{Backup, PasskeyCredential, PasskeyCredentialStore as _, PasskeyRecord};
use user_domain::password_reset::CredentialResetHook;
use user_domain::social::{
    SocialFlowError, SocialIdentity, SocialIdentityRepository as _, SocialProfile, SocialProvider,
    SocialProviderClient, SocialProviders,
};
use user_domain::two_factor::{EnrollmentError, TwoFactorEnrollment as _};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PasskeyCredentialsReset, PgPasskeyCredentials, PgSocialIdentities, PgTwoFactorEnrollment,
    PgUserRepository,
};

use crate::authenticator::Authenticator;
use crate::in_process::{Call, Reply, Stack};
use crate::support::database_url;

const PASSWORD: &str = "Granite-Lantern-3318";
const RESET_HASH: &str = "$argon2id$v=19$m=8,t=1,p=1$c29tZXNhbHQ$cmVzZXQtcGFzc3dvcmQ";

/// A signed-in, confirmed account.
struct Owner {
    email: String,
    token: String,
}

async fn owner(stack: &Stack, pool: &PgPool, email: &str) -> Owner {
    let body = json!({"email": email, "initials": "AR", "password": PASSWORD});
    let created = stack.post("/api/users", body).await;
    assert_eq!(created.status, 201, "{}", created.body);
    sqlx::query("UPDATE users SET confirmed = TRUE WHERE email = $1")
        .bind(email)
        .execute(pool)
        .await
        .unwrap();
    let body = json!({"email": email, "password": PASSWORD});
    let signed_in = stack.post("/api/signin", body).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    Owner {
        email: email.to_owned(),
        token: signed_in.json()["access_token"]
            .as_str()
            .unwrap()
            .to_owned(),
    }
}

async fn authorized(stack: &Stack, owner: &Owner, path: &str, body: Value) -> Reply {
    stack
        .send(Call {
            method: "POST",
            path,
            bearer: Some(&owner.token),
            body: Some(body),
        })
        .await
}

/// A change of the account that holds its row locked and has not committed yet.
struct Reset(Transaction<'static, Postgres>);

impl Reset {
    /// Locks the row of `owner`, and `table` against writes so that the request cannot insert
    /// into it before the change commits.
    async fn begin(pool: &PgPool, owner: &Owner, table: Option<&'static str>) -> Self {
        let mut transaction = pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM users WHERE email = $1 FOR UPDATE")
            .bind(&owner.email)
            .execute(&mut *transaction)
            .await
            .unwrap();
        if let Some(table) = table {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "LOCK TABLE {table} IN EXCLUSIVE MODE"
            )))
            .execute(&mut *transaction)
            .await
            .unwrap();
        }
        Self(transaction)
    }

    /// Once the request waits for a lock: replaces the password and the address, and commits.
    async fn commit_once_waited_for(mut self, pool: &PgPool, owner: &Owner) {
        for _ in 0..400 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if waiting > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        sqlx::query(
            "UPDATE users SET password = $2, email = $3, normalized_email = $3 WHERE email = $1",
        )
        .bind(&owner.email)
        .bind(RESET_HASH)
        .bind(format!("new-{}", owner.email))
        .execute(&mut *self.0)
        .await
        .unwrap();
        self.0.commit().await.unwrap();
    }
}

/// The password, the address and whether the second factor is on.
async fn account(pool: &PgPool) -> (String, String, bool) {
    sqlx::query_as("SELECT password, email, two_factor_enabled FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, statement: &'static str) -> i64 {
    sqlx::query_scalar(statement).fetch_one(pool).await.unwrap()
}

/// Starts the setup of the second factor and answers a code of its secret.
async fn set_up_second_factor(stack: &Stack, owner: &Owner) -> String {
    let setup = authorized(stack, owner, "/api/2fa/setup", json!({})).await;
    assert_eq!(setup.status, 200, "{}", setup.body);
    let secret = setup.json()["secret"].as_str().unwrap().to_owned();
    Builder::new()
        .with_secret(Secret::try_from_base32(&secret).unwrap())
        .with_digits(6)
        .with_skew(0)
        .build_noncompliant()
        .generate(stack.now())
        .to_string()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn turning_the_second_factor_on_does_not_write_over_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "enable@example.com").await;
    let code = set_up_second_factor(&stack, &owner).await;
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        authorized(
            &stack,
            &owner,
            "/api/2fa/confirm",
            json!({"twoFactorCode": code})
        ),
        reset.commit_once_waited_for(&pool, &owner),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    assert_eq!(
        account(&pool).await,
        (
            RESET_HASH.to_owned(),
            "new-enable@example.com".to_owned(),
            false
        )
    );
    let codes = count(&pool, "SELECT count(*) FROM recovery_codes").await;
    assert_eq!(codes, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn turning_the_second_factor_off_does_not_write_over_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "disable@example.com").await;
    let code = set_up_second_factor(&stack, &owner).await;
    let confirmed = authorized(
        &stack,
        &owner,
        "/api/2fa/confirm",
        json!({"twoFactorCode": code}),
    )
    .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    // A recovery code is spent without writing the row of the account.
    let recovery = confirmed.json()["recovery_codes"][0].clone();
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        authorized(
            &stack,
            &owner,
            "/api/2fa/disable",
            json!({"twoFactorCode": recovery})
        ),
        reset.commit_once_waited_for(&pool, &owner),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    assert_eq!(
        account(&pool).await,
        (
            RESET_HASH.to_owned(),
            "new-disable@example.com".to_owned(),
            true
        )
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_passkey_registration_does_not_survive_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "passkey@example.com").await;
    let options = authorized(&stack, &owner, "/api/passkeys/register/options", json!({})).await;
    assert_eq!(options.status, 200, "{}", options.body);
    let options = options.json();
    let body = json!({
        "challengeId": options["challenge_id"],
        "credential": Authenticator::new().create(&options["public_key"]),
        "label": "Software authenticator",
    });
    let reset = Reset::begin(&pool, &owner, Some("passkey_credentials")).await;

    let (reply, ()) = tokio::join!(
        authorized(&stack, &owner, "/api/passkeys/register/complete", body),
        reset.commit_once_waited_for(&pool, &owner),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    let passkeys = count(&pool, "SELECT count(*) FROM passkey_credentials").await;
    assert_eq!(passkeys, 0);
}

/// A provider whose account is named by the code of the callback.
#[derive(Debug)]
struct Provider(SocialProvider);

#[async_trait::async_trait]
impl SocialProviderClient for Provider {
    fn provider(&self) -> SocialProvider {
        self.0
    }

    fn authorization_url(&self, state: &str, _code_challenge: &str) -> String {
        format!("https://provider.example/authorize?state={state}")
    }

    async fn exchange_code(&self, code: &str, _verifier: &str) -> Result<String, SocialFlowError> {
        Ok(code.to_owned())
    }

    async fn fetch_profile(&self, _token: &str) -> Result<SocialProfile, SocialFlowError> {
        Err(SocialFlowError::EmailUnavailable)
    }

    async fn fetch_provider_id(&self, token: &str) -> Result<String, SocialFlowError> {
        Ok(token.to_owned())
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_social_link_does_not_survive_a_reset(pool: PgPool) {
    let providers = SocialProviders::new(
        SocialProvider::ALL
            .into_iter()
            .map(|provider| -> Arc<dyn SocialProviderClient> { Arc::new(Provider(provider)) })
            .collect(),
    );
    let stack = Stack::new(&database_url(&pool).await).with_social(providers);
    let owner = owner(&stack, &pool, "social@example.com").await;
    let started = authorized(
        &stack,
        &owner,
        "/api/social-identities/github/link",
        json!({}),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.json()["authorization_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, state) = url.split_once("state=").unwrap();
    let cookie = started.headers["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let path = format!("/api/auth/social/github/callback?code=account-1&state={state}");
    let reset = Reset::begin(&pool, &owner, Some("social_identities")).await;

    let (reply, ()) = tokio::join!(
        stack.get_with_cookie(&path, &cookie),
        reset.commit_once_waited_for(&pool, &owner),
    );

    let location = reply.headers["location"].to_str().unwrap();
    assert!(location.contains("link_session_ended"), "{location}");
    let links = count(&pool, "SELECT count(*) FROM social_identities").await;
    assert_eq!(links, 0);
}

const ROUNDS: usize = 30;

/// The guarded writes of one account, all started against its password reset: every one either
/// commits before the reset, which then removes what it stored, or finds the new password. None
/// meets a deadlock.
#[sqlx::test(migrator = "MIGRATOR")]
async fn guarded_writes_during_resets_never_deadlock_and_leave_nothing(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let passkeys = PgPasskeyCredentials::new(pool.clone());
    let links = PgSocialIdentities::new(pool.clone());
    let factor = PgTwoFactorEnrollment::new(
        pool.clone(),
        CachedUserRepository::new(
            Arc::new(users.clone()),
            Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
                SystemTime::UNIX_EPOCH,
            )))),
        ),
    );
    for round in 0..ROUNDS {
        let number = u64::try_from(round).unwrap();
        let id = format!("00000000-0000-4000-8000-{round:012}");
        let owner = User::restore(record(&id, &format!("round-{round}@example.com")));
        users.save(&owner).await.unwrap();
        let resetting = {
            let (pool, owner) = (pool.clone(), User::restore(owner.record().clone()));
            tokio::spawn(async move {
                let social = SocialIdentitiesReset::new(
                    "user.events.v1".to_owned(),
                    Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
                    Arc::new(SequenceUuidGenerator::starting_at(
                        number.saturating_mul(10),
                    )),
                );
                let hooks: Vec<Arc<dyn CredentialResetHook>> =
                    vec![Arc::new(PasskeyCredentialsReset), Arc::new(social)];
                crate::oauth_overlap::reset_password(&pool, &owner, hooks).await;
            })
        };
        let credential = PasskeyCredential::register(
            format!("passkey-{round}"),
            id.clone(),
            passkey_record(round),
            "Phone",
            SystemTime::UNIX_EPOCH,
        );
        let link = SocialIdentity::new(
            format!("link-{round}"),
            SocialProvider::Github,
            format!("account-{round}"),
            id,
            SystemTime::UNIX_EPOCH,
        );

        let (saved, linked, disabled) = tokio::join!(
            passkeys.save_if_password(&credential, owner.password_hash()),
            links.link_if_password(&link, None, owner.password_hash()),
            factor.disable(&owner, &[]),
        );

        resetting.await.unwrap();
        assert!(saved.is_ok() && linked.is_ok(), "round {round}");
        assert!(
            matches!(disabled, Ok(()) | Err(EnrollmentError::CredentialsChanged)),
            "round {round}: {disabled:?}"
        );
        assert_eq!(
            passkeys.find_by_user_id(&credential.user_id).await.unwrap(),
            [],
            "round {round}"
        );
        let password: String = sqlx::query_scalar("SELECT password FROM users WHERE id = $1::uuid")
            .bind(&credential.user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_ne!(password, owner.password_hash(), "round {round}");
        let left = count(&pool, "SELECT count(*) FROM social_identities").await;
        assert_eq!(left, 0, "round {round}");
    }
}

fn passkey_record(round: usize) -> PasskeyRecord {
    PasskeyRecord {
        credential_id: format!("credential-{round}"),
        public_key: b"key".to_vec(),
        sign_count: 0,
        transports: Vec::new(),
        aaguid: uuid::Uuid::nil(),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: false,
            status: false,
        },
        uv_initialized: true,
        user_handle: b"handle".to_vec(),
    }
}
