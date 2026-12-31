//! The store of the lockout is lost and nothing stands in for it: password and passkey sign-in
//! answer 503 with `Retry-After` and open no session, and once the store is back 19 failures do not
//! lock an account and the 20th does. `valkey_fallback.rs` has the service with its standby.
//!
//! The loss is a store whose address nothing listens on, so no compose container is stopped.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use shared_domain::UuidGenerator as _;
use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore};
use sqlx::PgPool;
use user_domain::credential::PasswordHasher as _;
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Argon2PasswordHasher;

use crate::in_process::Stack;
use crate::support::{database_url, from_environment};

const PASSWORD: &str = "Quartz-Marble-4471";
const WRONG_PASSWORD: &str = "Wrong-Anvil-9082";
/// The hint the dead store gives, so that the header can be told from any default.
const RETRY_AFTER: Duration = Duration::from_secs(7);
/// The identifier of a credential, as the unpadded base64url of `[1, 2, 3, 4]`.
const CREDENTIAL_ID: &str = "AQIDBA";

fn store(url: &str) -> Arc<dyn KeyValueStore> {
    Arc::new(
        ValkeyStore::new(ValkeySettings {
            url: url.to_owned(),
            connect_timeout: Duration::from_millis(500),
            command_timeout: Duration::from_millis(250),
            retry_after: RETRY_AFTER,
            ca_pem: None,
        })
        .expect("a valid URL"),
    )
}

/// A store that is gone: the port refuses every connection.
fn lost() -> Arc<dyn KeyValueStore> {
    store("redis://127.0.0.1:1/0")
}

/// The Valkey of the compose stack.
pub(crate) fn running() -> Arc<dyn KeyValueStore> {
    let url = from_environment("VALKEY_URL")
        .expect("VALKEY_URL is not set; run the tests through `make`")
        .into_string()
        .unwrap();
    store(&url)
}

async fn seed(pool: &PgPool, email: &str) -> String {
    let hash = Argon2PasswordHasher::with_params(8, 1, 1)
        .hash(PASSWORD)
        .await
        .expect("a hash");
    let id = UuidV7Generator.generate().to_string();
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', $4, true, true)",
    )
    .bind(&id)
    .bind(email)
    .bind(normalize_email(email))
    .bind(hash)
    .execute(pool)
    .await
    .expect("the user is stored");
    id
}

pub(crate) async fn sessions_of(pool: &PgPool, user_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn passkey_for(pool: &PgPool, user_id: &str, email: &str) {
    sqlx::query(
        "INSERT INTO passkey_credentials (id, user_id, credential_id, public_key, user_handle, label, created_at) \
         VALUES ($1, $2, $3, '\\x00', '\\x00', 'test key', now())",
    )
    .bind(format!("credential-{user_id}"))
    .bind(user_id)
    .bind(CREDENTIAL_ID)
    .execute(pool)
    .await
    .expect("the credential is stored");
    sqlx::query(
        "INSERT INTO passkey_challenges (id, purpose, challenge, options, state, created_at, expires_at, email, user_id) \
         VALUES ($1, 'authentication', 'c', '{}', '{}', now(), TIMESTAMPTZ '2100-01-01 00:00:00+00', $2, $3)",
    )
    .bind(format!("challenge-{user_id}"))
    .bind(email)
    .bind(user_id)
    .execute(pool)
    .await
    .expect("the challenge is stored");
}

/// The answer of the authenticator to the challenge of [`passkey_for`].
pub(crate) fn passkey_answer(user_id: &str) -> Value {
    json!({
        "challengeId": format!("challenge-{user_id}"),
        "credential": {
            "id": CREDENTIAL_ID,
            "rawId": CREDENTIAL_ID,
            "type": "public-key",
            "response": {},
        },
    })
}

pub(crate) fn retry_after(reply: &crate::in_process::Reply) -> &str {
    reply
        .headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn password_sign_in_answers_503_with_retry_after_and_opens_no_session(pool: PgPool) {
    let url = database_url(&pool).await;
    let email = "valkey-lost-password@outage.example";
    let user_id = seed(&pool, email).await;
    let mut stack = Stack::new(&url);
    stack.replace_lockout(lost());

    let right = stack
        .post("/api/signin", json!({"email": email, "password": PASSWORD}))
        .await;
    let wrong = stack
        .post(
            "/api/signin",
            json!({"email": email, "password": WRONG_PASSWORD}),
        )
        .await;

    for reply in [&right, &wrong] {
        assert_eq!(reply.status, 503, "{}", reply.body);
        assert_eq!(retry_after(reply), "7");
    }
    assert_eq!(sessions_of(&pool, &user_id).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn passkey_sign_in_answers_503_with_retry_after_and_opens_no_session(pool: PgPool) {
    let url = database_url(&pool).await;
    let email = "valkey-lost-passkey@outage.example";
    let user_id = seed(&pool, email).await;
    passkey_for(&pool, &user_id, email).await;
    let mut stack = Stack::new(&url);
    stack.replace_lockout(lost());

    let reply = stack
        .post("/api/passkeys/signin/complete", passkey_answer(&user_id))
        .await;

    assert_eq!(reply.status, 503, "{}", reply.body);
    assert_eq!(retry_after(&reply), "7");
    assert_eq!(sessions_of(&pool, &user_id).await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn after_the_store_is_back_19_failures_do_not_lock_and_the_20th_does(pool: PgPool) {
    let url = database_url(&pool).await;
    let email = format!("valkey-back-{}@outage.example", UuidV7Generator.generate());
    let user_id = seed(&pool, &email).await;
    let mut stack = Stack::new(&url);
    stack.replace_lockout(lost());
    let down = stack
        .post("/api/signin", json!({"email": email, "password": PASSWORD}))
        .await;
    assert_eq!(down.status, 503);

    // The store is back and empty: the address of the account is new to it.
    stack.replace_lockout(running());
    for attempt in 1..=19 {
        let reply = stack
            .post(
                "/api/signin",
                json!({"email": email, "password": WRONG_PASSWORD}),
            )
            .await;
        assert_eq!(reply.status, 401, "failure {attempt}: {}", reply.body);
    }
    let twentieth = stack
        .post(
            "/api/signin",
            json!({"email": email, "password": WRONG_PASSWORD}),
        )
        .await;
    assert_eq!(twentieth.status, 423, "{}", twentieth.body);
    assert_ne!(retry_after(&twentieth), "");
    let locked = stack
        .post("/api/signin", json!({"email": email, "password": PASSWORD}))
        .await;
    assert_eq!(locked.status, 423, "the right password is refused as well");
    assert_eq!(sessions_of(&pool, &user_id).await, 0);
}
