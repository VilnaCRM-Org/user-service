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
use user_domain::email_change::EmailChangeWrite;
use user_domain::passkey::{Backup, PasskeyCredential, PasskeyCredentialStore as _, PasskeyRecord};
use user_domain::password_reset::CredentialResetHook;
use user_domain::profile::{OtherSessions, ProfileChange, ProfileError, ProfileStore as _};
use user_domain::social::{
    LinkGuard, SocialFlowError, SocialIdentity, SocialIdentityRepository as _, SocialProfile,
    SocialProvider, SocialProviderClient, SocialProviders,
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

pub(crate) const PASSWORD: &str = "Granite-Lantern-3318";
const RESET_HASH: &str = "$argon2id$v=19$m=8,t=1,p=1$c29tZXNhbHQ$cmVzZXQtcGFzc3dvcmQ";

/// A signed-in, confirmed account.
pub(crate) struct Owner {
    pub(crate) email: String,
    pub(crate) token: String,
}

pub(crate) async fn owner(stack: &Stack, pool: &PgPool, email: &str) -> Owner {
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

pub(crate) async fn authorized(stack: &Stack, owner: &Owner, path: &str, body: Value) -> Reply {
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
    async fn commit_once_waited_for(self, pool: &PgPool, owner: &Owner) {
        self.commit_change(pool, owner, Change::PasswordAndAddress)
            .await;
    }

    /// Once the request waits for a lock: makes `change` and commits.
    async fn commit_change(mut self, pool: &PgPool, owner: &Owner, change: Change) {
        lock_waited_for(pool).await;
        let statement = match change {
            Change::PasswordAndAddress => {
                "UPDATE users SET password = $2, email = 'new-' || email, \
                 normalized_email = 'new-' || email WHERE email = $1"
            }
            Change::Password => "UPDATE users SET password = $2 WHERE email = $1",
            Change::Address => {
                "UPDATE users SET email = 'new-' || email, \
                 normalized_email = 'new-' || email WHERE email = $1 AND $2 <> ''"
            }
            Change::Deletion => "DELETE FROM users WHERE email = $1 AND $2 <> ''",
        };
        sqlx::query(statement)
            .bind(&owner.email)
            .bind(RESET_HASH)
            .execute(&mut *self.0)
            .await
            .unwrap();
        self.0.commit().await.unwrap();
    }
}

/// What the change that runs beside a request does to the account.
#[derive(Debug, Clone, Copy)]
enum Change {
    PasswordAndAddress,
    Password,
    Address,
    Deletion,
}

/// Returns once a statement of this database waits for a lock, or after ten seconds.
async fn lock_waited_for(pool: &PgPool) {
    lock_waiters(pool, 1).await;
}

/// Waits until `count` requests or changes wait for a lock.
async fn lock_waiters(pool: &PgPool, count: i64) {
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The password, the address and whether the second factor is on.
async fn account(pool: &PgPool) -> (String, String, bool) {
    sqlx::query_as("SELECT password, email, two_factor_enabled FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn count(pool: &PgPool, statement: &'static str) -> i64 {
    sqlx::query_scalar(statement).fetch_one(pool).await.unwrap()
}

/// Starts the setup of the second factor and answers a code of its secret.
pub(crate) async fn set_up_second_factor(stack: &Stack, owner: &Owner) -> String {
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

    /// The code of the callback is the address of the provider account too.
    async fn fetch_profile(&self, token: &str) -> Result<SocialProfile, SocialFlowError> {
        Ok(SocialProfile {
            email: token.to_owned(),
            name: "Ann Reed".to_owned(),
            provider_id: token.to_owned(),
            email_verified: true,
        })
    }

    async fn fetch_provider_id(&self, token: &str) -> Result<String, SocialFlowError> {
        Ok(token.to_owned())
    }
}

fn providers() -> SocialProviders {
    SocialProviders::new(
        SocialProvider::ALL
            .into_iter()
            .map(|provider| -> Arc<dyn SocialProviderClient> { Arc::new(Provider(provider)) })
            .collect(),
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_social_link_does_not_survive_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await).with_social(providers());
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

/// Makes the account one whose owner knows no password, as a social sign-up leaves it.
pub(crate) async fn forget_the_password(pool: &PgPool) {
    sqlx::query("UPDATE users SET has_password = FALSE")
        .execute(pool)
        .await
        .unwrap();
}

pub(crate) async fn id_of(pool: &PgPool, owner: &Owner) -> String {
    sqlx::query_scalar("SELECT id::text FROM users WHERE email = $1")
        .bind(&owner.email)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_first_password_does_not_write_over_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "first@example.com").await;
    forget_the_password(&pool).await;
    let id = id_of(&pool, &owner).await;
    let mutation = format!(
        "mutation {{ setPasswordUser(input: {{id: \"/api/users/{id}\", \
         newPassword: \"{PASSWORD}-2\"}}) {{ user {{ id }} }} }}"
    );
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        stack.graphql(&mutation, Some(&owner.token)),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert!(
        reply.body.contains("Re-authentication required."),
        "{}",
        reply.body
    );
    assert_eq!(account(&pool).await.0, RESET_HASH);
}

/// `PUT /api/users/{id}` with a new password, beside `change`.
async fn a_password_change_beside(pool: PgPool, email: &str, change: Change) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, email).await;
    let path = format!("/api/users/{}", id_of(&pool, &owner).await);
    let body = json!({
        "email": owner.email,
        "initials": "AR",
        "oldPassword": PASSWORD,
        "newPassword": format!("{PASSWORD}-2"),
    });
    let before = account(&pool).await.0;
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        stack.send(Call {
            method: "PUT",
            path: &path,
            bearer: Some(&owner.token),
            body: Some(body),
        }),
        reset.commit_change(&pool, &owner, change),
    );

    assert_eq!(reply.status, 403, "{}", reply.body);
    let expected = match change {
        Change::Password => RESET_HASH.to_owned(),
        Change::PasswordAndAddress | Change::Address | Change::Deletion => before,
    };
    assert_eq!(account(&pool).await.0, expected);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_does_not_write_over_a_reset(pool: PgPool) {
    a_password_change_beside(pool, "change@example.com", Change::Password).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_is_refused_once_the_address_has_changed(pool: PgPool) {
    a_password_change_beside(pool, "moved@example.com", Change::Address).await;
}

/// A sign-in with a provider account that has the address of the account, beside `change`. Returns
/// the status, the number of links and the number of sessions the sign-in opened.
async fn an_automatic_link_beside(pool: &PgPool, change: Change) -> (u16, i64, i64) {
    let stack = Stack::new(&database_url(pool).await).with_social(providers());
    let owner = owner(&stack, pool, "auto@example.com").await;
    let started = stack.get_with_cookie("/api/auth/social/github", "").await;
    let location = started.headers["location"].to_str().unwrap();
    let (_, state) = location.split_once("state=").unwrap();
    let cookie = started.headers["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let path = format!(
        "/api/auth/social/github/callback?code={}&state={state}",
        owner.email
    );
    let sessions = "SELECT count(*) FROM auth_sessions";
    let before = count(pool, sessions).await;
    let reset = Reset::begin(pool, &owner, Some("social_identities")).await;

    let (reply, ()) = tokio::join!(
        stack.get_with_cookie(&path, &cookie),
        reset.commit_change(pool, &owner, change),
    );

    let links = count(pool, "SELECT count(*) FROM social_identities").await;
    let opened = count(pool, sessions).await.saturating_sub(before);
    (reply.status, links, opened)
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_automatic_link_is_not_made_to_a_deleted_account(pool: PgPool) {
    let outcome = an_automatic_link_beside(&pool, Change::Deletion).await;

    assert_eq!(outcome, (409, 0, 0));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_automatic_link_is_not_made_once_the_address_has_changed(pool: PgPool) {
    let outcome = an_automatic_link_beside(&pool, Change::Address).await;

    assert_eq!(outcome, (409, 0, 0));
}

/// A reset alone proves control of the address that the link rests on, so the link stands; no
/// session is opened for the account as it was read.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_automatic_link_beside_a_password_reset_opens_no_session(pool: PgPool) {
    let (status, links, opened) = an_automatic_link_beside(&pool, Change::Password).await;

    assert_eq!((links, opened), (1, 0));
    assert_ne!(status, 200);
}

/// Holds a removal between its delete and what it does next: the delete of the row `id` of
/// `table` waits for a lock that the returned connection holds.
async fn pause_the_removal(
    pool: &PgPool,
    table: &str,
    id: &str,
) -> sqlx::pool::PoolConnection<Postgres> {
    let mut holder = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(621)")
        .execute(&mut *holder)
        .await
        .unwrap();
    for statement in [
        "CREATE FUNCTION pause_removal() RETURNS trigger LANGUAGE plpgsql AS \
         'BEGIN PERFORM pg_advisory_xact_lock(621); RETURN OLD; END'"
            .to_owned(),
        format!(
            "CREATE TRIGGER pause_removal AFTER DELETE ON {table} FOR EACH ROW \
             WHEN (OLD.id = '{id}') EXECUTE FUNCTION pause_removal()"
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(pool)
            .await
            .unwrap();
    }
    holder
}

/// Once the removal is held: what a reset does to the other ways to sign in, then lets it go on.
async fn reset_while_paused(
    pool: &PgPool,
    mut holder: sqlx::pool::PoolConnection<Postgres>,
    delete_the_other: &'static str,
) {
    lock_waited_for(pool).await;
    let mut reset = pool.begin().await.unwrap();
    sqlx::query(delete_the_other)
        .execute(&mut *reset)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET password = $1, has_password = TRUE")
        .bind(RESET_HASH)
        .execute(&mut *reset)
        .await
        .unwrap();
    reset.commit().await.unwrap();
    sqlx::query("SELECT pg_advisory_unlock(621)")
        .execute(&mut *holder)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removed_passkey_is_not_put_back_after_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "removal@example.com").await;
    forget_the_password(&pool).await;
    let user_id = id_of(&pool, &owner).await;
    let passkeys = PgPasskeyCredentials::new(pool.clone());
    for number in 1..=2 {
        let credential = PasskeyCredential::register(
            format!("passkey-{number}"),
            user_id.clone(),
            passkey_record(number),
            "Phone",
            SystemTime::UNIX_EPOCH,
        );
        assert!(passkeys.save(&credential).await.unwrap());
    }
    let holder = pause_the_removal(&pool, "passkey_credentials", "passkey-1").await;

    let (reply, ()) = tokio::join!(
        stack.send(Call {
            method: "DELETE",
            path: "/api/passkeys/passkey-1",
            bearer: Some(&owner.token),
            body: None,
        }),
        reset_while_paused(
            &pool,
            holder,
            "DELETE FROM passkey_credentials WHERE id = 'passkey-2'"
        ),
    );

    assert_eq!(reply.status, 204, "{}", reply.body);
    let left = count(&pool, "SELECT count(*) FROM passkey_credentials").await;
    assert_eq!(left, 0);
}

/// Once the removal is held: a reset that asks for the links first, so that it runs after the
/// removal has committed and before the links are counted again.
async fn reset_before_the_recount(pool: &PgPool, mut holder: sqlx::pool::PoolConnection<Postgres>) {
    lock_waited_for(pool).await;
    let resetting = async {
        let mut reset = pool.begin().await.unwrap();
        for statement in [
            "LOCK TABLE social_identities IN ACCESS EXCLUSIVE MODE",
            "DELETE FROM social_identities WHERE id = 'link-2'",
        ] {
            sqlx::query(statement).execute(&mut *reset).await.unwrap();
        }
        sqlx::query("UPDATE users SET password = $1, has_password = TRUE")
            .bind(RESET_HASH)
            .execute(&mut *reset)
            .await
            .unwrap();
        reset.commit().await.unwrap();
    };
    let releasing = async {
        lock_waiters(pool, 2).await;
        sqlx::query("SELECT pg_advisory_unlock(621)")
            .execute(&mut *holder)
            .await
            .unwrap();
    };
    tokio::join!(resetting, releasing);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removed_link_is_not_put_back_after_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await).with_social(providers());
    let owner = owner(&stack, &pool, "unlink@example.com").await;
    forget_the_password(&pool).await;
    let user_id = id_of(&pool, &owner).await;
    let links = PgSocialIdentities::new(pool.clone());
    for (id, provider) in [
        ("link-1", SocialProvider::Github),
        ("link-2", SocialProvider::Google),
    ] {
        let link = SocialIdentity::new(
            id.to_owned(),
            provider,
            id.to_owned(),
            user_id.clone(),
            SystemTime::UNIX_EPOCH,
        );
        links.insert(&link).await.unwrap();
    }
    let holder = pause_the_removal(&pool, "social_identities", "link-1").await;

    let mutation =
        "mutation { unlinkSocialIdentityUser(input: {provider: \"github\"}) { clientMutationId } }";

    let (reply, ()) = tokio::join!(
        stack.graphql(mutation, Some(&owner.token)),
        reset_before_the_recount(&pool, holder),
    );

    assert!(!reply.body.contains("errors"), "{}", reply.body);
    let left = count(&pool, "SELECT count(*) FROM social_identities").await;
    assert_eq!(left, 0);
}

const SESSIONS: &str = "SELECT count(*) FROM auth_sessions";

/// The reset removes the link while a sign-in through it runs: the sign-in read the account
/// before, or finds no link to record its use on.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_social_sign_in_does_not_survive_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await).with_social(providers());
    let owner = owner(&stack, &pool, "linked@example.com").await;
    let link = SocialIdentity::new(
        "link-1".to_owned(),
        SocialProvider::Github,
        "account-1".to_owned(),
        id_of(&pool, &owner).await,
        SystemTime::UNIX_EPOCH,
    );
    PgSocialIdentities::new(pool.clone())
        .insert(&link)
        .await
        .unwrap();
    let started = stack.get_with_cookie("/api/auth/social/github", "").await;
    let location = started.headers["location"].to_str().unwrap();
    let (_, state) = location.split_once("state=").unwrap();
    let cookie = started.headers["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let path = format!("/api/auth/social/github/callback?code=account-1&state={state}");
    let before = count(&pool, SESSIONS).await;
    let mut reset = Reset::begin(&pool, &owner, None).await;
    sqlx::query("DELETE FROM social_identities")
        .execute(&mut *reset.0)
        .await
        .unwrap();

    let (reply, ()) = tokio::join!(
        stack.get_with_cookie(&path, &cookie),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert_eq!(reply.status, 400, "{}", reply.body);
    assert_eq!(reply.json()["error_code"], "account_changed");
    assert_eq!(count(&pool, SESSIONS).await, before);
}

/// The second factor is turned on while a password sign-in runs: the sign-in that did not ask for
/// it opens no session.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_in_does_not_skip_a_second_factor_that_is_turned_on(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "factor@example.com").await;
    let before = count(&pool, SESSIONS).await;
    let mut enabling = Reset::begin(&pool, &owner, None).await;
    sqlx::query("UPDATE users SET two_factor_enabled = TRUE")
        .execute(&mut *enabling.0)
        .await
        .unwrap();
    let body = json!({"email": owner.email, "password": PASSWORD});

    let (reply, ()) = tokio::join!(stack.post("/api/signin", body), async {
        lock_waited_for(&pool).await;
        enabling.0.commit().await.unwrap();
    });

    assert_eq!(reply.status, 401, "{}", reply.body);
    assert_eq!(count(&pool, SESSIONS).await, before);
}

/// A second factor whose completion runs beside a change of the password is answered as a password
/// sign-in that the change overtook.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_factor_overtaken_by_a_reset_is_a_401(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "step@example.com").await;
    let code = set_up_second_factor(&stack, &owner).await;
    let body = json!({"twoFactorCode": code});
    let confirmed = authorized(&stack, &owner, "/api/2fa/confirm", body).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    let body = json!({"email": owner.email, "password": PASSWORD});
    let pending = stack.post("/api/signin", body).await.json()["pending_session_id"].clone();
    let code = confirmed.json()["recovery_codes"][0].clone();
    let body = json!({"pendingSessionId": pending, "twoFactorCode": code});
    let reset = Reset::begin(&pool, &owner, Some("auth_sessions")).await;

    let (reply, ()) = tokio::join!(
        stack.post("/api/signin/2fa", body),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    assert_eq!(reply.json()["detail"], "Invalid credentials.");
}

/// The account is unlinked from the provider after an automatic link looked for that record: the
/// link looks again before it commits.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_automatic_link_sees_an_unlink_that_commits_while_it_runs(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await).with_social(providers());
    let owner = owner(&stack, &pool, "relinked@example.com").await;
    let user_id = id_of(&pool, &owner).await;
    let started = stack.get_with_cookie("/api/auth/social/github", "").await;
    let location = started.headers["location"].to_str().unwrap();
    let (_, state) = location.split_once("state=").unwrap();
    let cookie = started.headers["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let path = format!(
        "/api/auth/social/github/callback?code={}&state={state}",
        owner.email
    );
    let mut unlink = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE social_identities IN EXCLUSIVE MODE")
        .execute(&mut *unlink)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO social_identity_unlinks (id, provider, provider_id, user_id, unlinked_at) \
         VALUES ('unlink-1', 'github', $1, $2, now())",
    )
    .bind(&owner.email)
    .bind(&user_id)
    .execute(&mut *unlink)
    .await
    .unwrap();

    let (reply, ()) = tokio::join!(stack.get_with_cookie(&path, &cookie), async {
        lock_waited_for(&pool).await;
        unlink.commit().await.unwrap();
    });

    assert_eq!(reply.status, 409, "{}", reply.body);
    assert_eq!(reply.json()["error_code"], "social_identity_unlinked");
    let links = count(&pool, "SELECT count(*) FROM social_identities").await;
    assert_eq!(links, 0);
}

/// A setup that read the account before a reset stores no secret.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_setup_does_not_write_over_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "setup@example.com").await;
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        authorized(&stack, &owner, "/api/2fa/setup", json!({})),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    let enrolled = "SELECT count(*) FROM users WHERE two_factor_secret IS NOT NULL";
    assert_eq!(count(&pool, enrolled).await, 0);
}

/// New recovery codes asked for before a reset are not stored after it.
#[sqlx::test(migrator = "MIGRATOR")]
async fn new_recovery_codes_do_not_outlive_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "codes@example.com").await;
    let code = set_up_second_factor(&stack, &owner).await;
    let body = json!({"twoFactorCode": code});
    let confirmed = authorized(&stack, &owner, "/api/2fa/confirm", body).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    let codes = "SELECT string_agg(r::text, ',' ORDER BY r::text) FROM recovery_codes r";
    let before: String = sqlx::query_scalar(codes).fetch_one(&pool).await.unwrap();
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        authorized(&stack, &owner, "/api/2fa/recovery-codes", json!({})),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert_eq!(reply.status, 401, "{}", reply.body);
    let after: String = sqlx::query_scalar(codes).fetch_one(&pool).await.unwrap();
    assert_eq!(after, before);
}

/// An update of the initials alone writes the pending address too, so it is refused as well.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_update_of_the_initials_does_not_write_over_a_reset(pool: PgPool) {
    let stack = Stack::new(&database_url(&pool).await);
    let owner = owner(&stack, &pool, "initials@example.com").await;
    let id = id_of(&pool, &owner).await;
    let mutation = format!(
        "mutation {{ updateUser(input: {{id: \"/api/users/{id}\", initials: \"ZZ\"}}) \
         {{ user {{ id }} }} }}"
    );
    sqlx::query("UPDATE users SET pending_email = 'next@example.com'")
        .execute(&pool)
        .await
        .unwrap();
    let reset = Reset::begin(&pool, &owner, None).await;

    let (reply, ()) = tokio::join!(
        stack.graphql(&mutation, Some(&owner.token)),
        reset.commit_change(&pool, &owner, Change::Password),
    );

    assert!(
        reply.body.contains("Re-authentication required."),
        "{}",
        reply.body
    );
    let pending = "SELECT count(*) FROM users WHERE pending_email = 'next@example.com'";
    assert_eq!(count(&pool, pending).await, 1);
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
            links.link_if_unchanged(&link, None, LinkGuard::Password(owner.password_hash())),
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

/// Automatic links started against a confirmed change of the address: each one is made while the
/// account still has the address, or not at all. None meets a deadlock.
#[sqlx::test(migrator = "MIGRATOR")]
async fn automatic_links_during_address_changes_never_deadlock(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let links = PgSocialIdentities::new(pool.clone());
    for round in 0..ROUNDS {
        let id = format!("00000000-0000-4000-8000-{round:012}");
        let owner = User::restore(record(&id, &format!("round-{round}@example.com")));
        users.save(&owner).await.unwrap();
        let changing = {
            let (pool, owner) = (pool.clone(), User::restore(owner.record().clone()));
            tokio::spawn(async move {
                crate::oauth_overlap::Ending::EmailChange
                    .apply(&pool, &owner)
                    .await;
            })
        };
        let link = SocialIdentity::new(
            format!("link-{round}"),
            SocialProvider::Github,
            format!("account-{round}"),
            id,
            SystemTime::UNIX_EPOCH,
        );

        let linked = links
            .link_if_unchanged(&link, None, LinkGuard::Address(owner.email()))
            .await;

        changing.await.unwrap();
        assert!(linked.is_ok(), "round {round}: {linked:?}");
    }
}

/// Password changes started against a reset of the same account. The reset wins, or the change
/// spent its token first; the password that was checked never comes back, and none meets a
/// deadlock.
#[sqlx::test(migrator = "MIGRATOR")]
async fn password_changes_during_resets_never_deadlock(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    for round in 0..ROUNDS {
        let id = format!("00000000-0000-4000-8000-{round:012}");
        let owner = User::restore(record(&id, &format!("round-{round}@example.com")));
        users.save(&owner).await.unwrap();
        let resetting = {
            let (pool, owner) = (pool.clone(), User::restore(owner.record().clone()));
            tokio::spawn(async move {
                crate::oauth_overlap::reset_password(&pool, &owner, Vec::new()).await;
            })
        };
        let mut changed = User::restore(owner.record().clone());
        changed.set_password_hash("$2y$12$changed".to_owned());
        let change = ProfileChange {
            user: &changed,
            checked: Some(&owner),
            revoke_others: Some(OtherSessions {
                keep_session_id: None,
                at: SystemTime::UNIX_EPOCH,
            }),
            email_change: EmailChangeWrite::Withdraw,
        };
        let profiles = crate::oauth_overlap::profile_store(&pool);

        let stored = profiles.store(&change, &|_| Ok(Vec::new())).await;

        let reset = resetting.await;
        let password: String = sqlx::query_scalar("SELECT password FROM users WHERE id = $1::uuid")
            .bind(owner.id().to_string())
            .fetch_one(&pool)
            .await
            .unwrap();
        if reset.is_ok() {
            assert_eq!(password, "$2y$12$reset", "round {round}");
            assert!(
                matches!(stored, Ok(()) | Err(ProfileError::CredentialsChanged)),
                "round {round}: {stored:?}"
            );
        } else {
            assert_eq!((stored, password.as_str()), (Ok(()), "$2y$12$changed"));
        }
    }
}

pub(crate) fn passkey_record(round: usize) -> PasskeyRecord {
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
