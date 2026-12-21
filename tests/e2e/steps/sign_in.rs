//! Steps of the sign-in features (`signin*.feature`, `account_lockout.feature`), in the PHP wording.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cucumber::{given, then, when};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{Value, json};
use service::bootstrap::argon2_hasher;
use shared_domain::UuidGenerator as _;
use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::id::UuidV7Generator;
use test_support::keys::JWT_PUBLIC_PEM;
use totp_rs::{Builder, Secret};
use user_domain::credential::PasswordHasher as _;
use user_domain::credential::SecretCipher as _;
use user_domain::lockout::{LockoutPolicy, LockoutStore as _};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::AesGcmSecretCipher;
use user_infrastructure::lockout::KeyValueLockoutStore;

use crate::world::{AppWorld, TWO_FACTOR_KEY, base_config};

/// The name of the cookie of the access token.
const COOKIE: &str = "__Host-auth_token";
/// The TOTP secret of the PHP scenarios.
pub(crate) const DEFAULT_TOTP_SECRET: &str = "JBSWY3DPEHPK3PXP";
/// What a sign-in may differ from another in time: the larger of this and 70 % of the first.
/// Where the secret of a 2FA setup of the scenario is remembered.
const SETUP_SECRET: &str = super::auth_gate::SECRET;
/// The key of the time step that the confirmation of the setup spent.
const CONFIRMED_STEP: &str = super::auth_gate::CONFIRMED_STEP;
/// The length of a TOTP time step in seconds.
pub(crate) const TIME_STEP_SECONDS: u64 = 30;

const TIMING_FLOOR_MS: f64 = 250.0;

/// The answers of a timing check: the fastest of this many is compared, which keeps one slow
/// answer (a cold pool, a busy machine) from deciding the check. Each sign-in is one failed
/// attempt, and the lockout opens at 20 per address, so a scenario with two checks stays far below.
pub(crate) const TIMING_SAMPLES: usize = 5;

/// What the sign-in steps remember between the steps of a scenario.
#[derive(Debug, Default)]
pub(crate) struct SignInScenario {
    pub(crate) email: Option<String>,
    pub(crate) texts: HashMap<String, String>,
    times: HashMap<String, f64>,
}

// Request bodies.

fn credentials(email: Option<&str>, password: Option<&str>, remember_me: bool) -> String {
    let mut body = serde_json::Map::new();
    if let Some(email) = email {
        body.insert("email".to_owned(), json!(email));
    }
    if let Some(password) = password {
        body.insert("password".to_owned(), json!(password));
    }
    if remember_me {
        body.insert("rememberMe".to_owned(), json!(true));
    }
    Value::Object(body).to_string()
}

fn prepare(world: &mut AppWorld, email: Option<&str>, password: Option<&str>, remember: bool) {
    world.sign_in.email = email.map(str::to_owned);
    world.set_request_body(credentials(email, password, remember));
}

#[given(expr = "signing in with email {string} and password {string}")]
pub(crate) fn signing_in(world: &mut AppWorld, email: String, password: String) {
    prepare(world, Some(&email), Some(&password), false);
}

// The PHP features continue a `Given` or a `Then` with `And`, which cucumber types after the
// keyword before it: the request and the credential steps are registered for those keywords too.

#[given(regex = r#"^(\w+) request is sen[dt] to "([^"]*)"$"#)]
async fn request_after_given(world: &mut AppWorld, method: String, path: String) {
    world.send(&method, &path, None, "").await;
}

#[given(expr = "the response status code should be {int}")]
fn status_after_given(world: &mut AppWorld, expected: u16) {
    assert_eq!(
        world.reply().status,
        expected,
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "signing in with email {string} and password {string}")]
fn signing_in_after_then(world: &mut AppWorld, email: String, password: String) {
    prepare(world, Some(&email), Some(&password), false);
}

#[given(expr = "signing in with email {string}, password {string} and remember me")]
fn signing_in_remembered(world: &mut AppWorld, email: String, password: String) {
    prepare(world, Some(&email), Some(&password), true);
}

#[given(expr = "signing in with email {string} and no password")]
fn signing_in_without_password(world: &mut AppWorld, email: String) {
    prepare(world, Some(&email), None, false);
}

#[given(expr = "signing in with no email and password {string}")]
fn signing_in_without_email(world: &mut AppWorld, password: String) {
    prepare(world, None, Some(&password), false);
}

#[given(expr = "signing in with email {string} and password {string} from IP {string}")]
fn signing_in_from_ip(world: &mut AppWorld, email: String, password: String, ip: String) {
    prepare(world, Some(&email), Some(&password), false);
    world.set_peer(ip.parse::<IpAddr>().expect("an IP address"));
}

#[given(expr = "signing in with email {string} and password {string} with User-Agent {string}")]
fn signing_in_with_agent(world: &mut AppWorld, email: String, password: String, agent: String) {
    prepare(world, Some(&email), Some(&password), false);
    world.add_request_header("user-agent", &agent);
}

#[given("sending empty body")]
fn sending_empty_body(world: &mut AppWorld) {
    // The one definition of the step: the sign-in and the user scenarios both send the body.
    world.draft.body = Some("{}".to_owned());
    world.set_request_body("{}".to_owned());
}

#[given("completing 2FA with the stored pending_session_id and a valid TOTP code")]
fn completing_two_factor(world: &mut AppWorld) {
    // The secret of the setup of the scenario when there is one, as in PHP.
    let secret = world
        .sign_in
        .texts
        .get(SETUP_SECRET)
        .cloned()
        .unwrap_or_else(|| DEFAULT_TOTP_SECRET.to_owned());
    match next_unspent_step(world) {
        Some(step) => complete_at_step(world, &secret, step),
        None => complete_with_secret(world, &secret),
    }
}

#[given("completing 2FA with the stored pending_session_id and the TOTP code that confirmed 2FA")]
fn completing_with_the_confirming_code(world: &mut AppWorld) {
    let secret = world
        .sign_in
        .texts
        .get(SETUP_SECRET)
        .cloned()
        .expect("the 2FA setup stored a secret");
    let step = confirmed_step(world).expect("2FA was confirmed in the scenario");
    complete_at_step(world, &secret, step);
}

/// The step that the confirmation of the scenario spent or the last code after it did.
fn confirmed_step(world: &AppWorld) -> Option<u64> {
    world.sign_in.texts.get(CONFIRMED_STEP)?.parse().ok()
}

/// After a confirmation in the scenario, the first step that is not spent: the confirmation spends
/// the step of its code (RFC 6238 section 5.2), so a sign-in needs a code of a later step. The
/// window accepts the current and the previous step only, so the clock of the scenario moves to
/// the start of that step. The step is recorded as spent.
fn next_unspent_step(world: &mut AppWorld) -> Option<u64> {
    let step = confirmed_step(world)?.saturating_add(1);
    let target = step.saturating_mul(TIME_STEP_SECONDS);
    if let Some(wait) = target.checked_sub(world.now()) {
        world
            .fakes()
            .clock
            .advance(std::time::Duration::from_secs(wait));
    }
    world
        .sign_in
        .texts
        .insert(CONFIRMED_STEP.to_owned(), step.to_string());
    Some(step)
}

fn complete_at_step(world: &mut AppWorld, secret: &str, step: u64) {
    let code = totp_code(secret, step.saturating_mul(TIME_STEP_SECONDS));
    let pending = pending_session_id(world);
    world.set_request_body(
        json!({ "pendingSessionId": pending, "twoFactorCode": code }).to_string(),
    );
}

#[given(expr = "completing 2FA with stored pending session and secret {string}")]
#[then(expr = "completing 2FA with stored pending session and secret {string}")]
fn completing_with_secret(world: &mut AppWorld, secret: String) {
    complete_with_secret(world, &secret);
}

#[given(expr = "completing 2FA with stored pending session and code {string}")]
fn completing_with_code(world: &mut AppWorld, code: String) {
    let pending = pending_session_id(world);
    world.set_request_body(
        json!({ "pendingSessionId": pending, "twoFactorCode": code }).to_string(),
    );
}

fn complete_with_secret(world: &mut AppWorld, secret: &str) {
    let code = totp_code(secret, world.now());
    let pending = pending_session_id(world);
    world.set_request_body(
        json!({ "pendingSessionId": pending, "twoFactorCode": code }).to_string(),
    );
}

/// The pending session of the scenario: the stored one, else the one of the last response.
fn pending_session_id(world: &AppWorld) -> String {
    world
        .sign_in
        .texts
        .get("pending_session_id")
        .cloned()
        .or_else(|| {
            world
                .reply()
                .json()
                .get("pending_session_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .expect("a pending_session_id was stored or answered")
}

/// The six-digit code of `secret` at `seconds` since the epoch (SHA-1, 30 s steps).
pub(crate) fn totp_code(secret: &str, seconds: u64) -> String {
    Builder::new()
        .with_secret(Secret::try_from_base32(secret).expect("a base32 secret"))
        .with_digits(6)
        .with_skew(0)
        .build_noncompliant()
        .generate(seconds)
        .to_string()
}

#[given(expr = "user with email {string} has two-factor enabled with secret {string}")]
async fn user_has_two_factor_with_secret(world: &mut AppWorld, email: String, secret: String) {
    store_two_factor_secret(world, &email, &secret).await;
}

/// Enables two-factor authentication for `email` with the TOTP secret `secret`, sealed as the service seals it.
/// The account is confirmed too: a second factor is set up only on a confirmed account.
pub(crate) async fn store_two_factor_secret(world: &mut AppWorld, email: &str, secret: &str) {
    let cipher = AesGcmSecretCipher::new("v1", TWO_FACTOR_KEY).expect("the key of the scenarios");
    let sealed = cipher.encrypt(secret).expect("the secret is sealed");
    sqlx::query(
        "UPDATE users SET two_factor_enabled = true, two_factor_secret = $1, confirmed = true WHERE normalized_email = $2",
    )
    .bind(sealed)
    .bind(normalize_email(email))
    .execute(&mut world.connect().await)
    .await
    .expect("the secret is stored");
}

// Users.

#[given(expr = "user with email {string} and password {string} exists")]
async fn user_exists(world: &mut AppWorld, email: String, password: String) {
    let hash = argon2_hasher(&base_config())
        .hash(&password)
        .await
        .expect("a hash");
    let id = UuidV7Generator.generate().to_string();
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', $4, false, true)",
    )
    .bind(id)
    .bind(&email)
    .bind(normalize_email(&email))
    .bind(hash)
    .execute(&mut world.connect().await)
    .await
    .expect("the user is stored");
    world.sign_in.email = Some(email);
}

#[given(expr = "user with email {string} does not exist")]
async fn user_does_not_exist(world: &mut AppWorld, email: String) {
    sqlx::query("DELETE FROM users WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .execute(&mut world.connect().await)
        .await
        .expect("the user is removed");
    world.sign_in.email = Some(email);
}

#[given(regex = r#"^user with email "([^"]*)" has (?:2FA|two-factor) enabled$"#)]
async fn user_has_two_factor(world: &mut AppWorld, email: String) {
    // As the PHP step does, the second factor has the default secret of the scenarios.
    user_has_two_factor_with_secret(world, email, DEFAULT_TOTP_SECRET.to_owned()).await;
}

#[given(expr = "user {string} has changed password to {string}")]
async fn user_changed_password(world: &mut AppWorld, email: String, password: String) {
    let hash = argon2_hasher(&base_config())
        .hash(&password)
        .await
        .expect("a hash");
    sqlx::query("UPDATE users SET password = $1 WHERE normalized_email = $2")
        .bind(hash)
        .bind(normalize_email(&email))
        .execute(&mut world.connect().await)
        .await
        .expect("the hash is stored");
}

// Lockout.

/// The address of the client of a scenario that names none: the peer of the test requests.
const DEFAULT_CLIENT: &str = "127.0.0.1";

/// Records `attempts` failed sign-ins of `email` from `client` in the lockout of the scenario.
async fn record_failures(world: &AppWorld, attempts: u32, email: &str, client: &str) {
    let kv: Arc<dyn KeyValueStore> =
        Arc::<test_support::kv::FakeKeyValueStore>::clone(&world.fakes().kv);
    let lockout = KeyValueLockoutStore::new(kv, LockoutPolicy::default());
    for _attempt in 0..attempts {
        lockout
            .record_failure(&normalize_email(email), client)
            .await
            .expect("the failure is recorded");
    }
}

#[given(
    regex = r#"^(\d+) failed sign-in attempts (?:have been|are) recorded for email "([^"]*)"$"#
)]
async fn failures_recorded(world: &mut AppWorld, attempts: u32, email: String) {
    record_failures(world, attempts, &email, DEFAULT_CLIENT).await;
}

#[given(
    regex = r#"^(\d+) failed sign-in attempts have been recorded for email "([^"]*)" from IP "([^"]*)"$"#
)]
async fn failures_recorded_from_ip(world: &mut AppWorld, attempts: u32, email: String, ip: String) {
    record_failures(world, attempts, &email, &ip).await;
}

#[given(
    regex = r#"^(\d+) failed sign-in attempts have been recorded for email "([^"]*)" from as many networks$"#
)]
async fn failures_recorded_from_many_networks(world: &mut AppWorld, attempts: u32, email: String) {
    for attempt in 0..attempts {
        let client = format!("10.{}.{}.1", attempt / 200, attempt % 200);
        record_failures(world, 1, &email, &client).await;
    }
}

#[given(regex = r"^(\d+) hours? (?:has|have) passed since the first failed attempt$")]
fn hours_passed(world: &mut AppWorld, hours: u64) {
    world
        .fakes()
        .clock
        .advance_minutes(hours.saturating_mul(60));
}

#[given(expr = "{int} minutes have passed since the first failed attempt")]
fn minutes_passed_since_first(world: &mut AppWorld, minutes: u64) {
    world.fakes().clock.advance_minutes(minutes);
}

#[given(expr = "{int} minutes have passed since the lockout")]
fn minutes_passed_since_lockout(world: &mut AppWorld, minutes: u64) {
    world.fakes().clock.advance_minutes(minutes);
}

// Responses.

pub(crate) fn access_token(world: &AppWorld) -> String {
    world
        .reply()
        .json()
        .get("access_token")
        .and_then(Value::as_str)
        .expect("the response holds an access token")
        .to_owned()
}

pub(crate) fn claims_of(token: &str) -> Value {
    let payload = token.split('.').nth(1).expect("a JWT has a payload");
    let bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .expect("a base64url payload");
    serde_json::from_slice(&bytes).expect("a JSON payload")
}

pub(crate) fn assert_signed(token: &str) {
    let key = DecodingKey::from_rsa_pem(JWT_PUBLIC_PEM).expect("an RSA public key");
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&["vilnacrm-api"]);
    validation.set_issuer(&["vilnacrm-user-service"]);
    // The clock of a scenario is not the clock of the machine.
    validation.validate_exp = false;
    validation.validate_nbf = false;
    jsonwebtoken::decode::<Value>(token, &key, &validation)
        .unwrap_or_else(|error| panic!("the token is not a valid RS256 JWT: {error}"));
}

fn cookie_value(world: &AppWorld, name: &str) -> String {
    let prefix = format!("{name}=");
    world
        .reply()
        .header_values("set-cookie")
        .into_iter()
        .find_map(|cookie| cookie.strip_prefix(&prefix))
        .and_then(|rest| rest.split(';').next())
        .expect("the cookie is set")
        .to_owned()
}

pub(crate) fn claim(world: &AppWorld, name: &str) -> Value {
    claims_of(&access_token(world))
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("the token has no `{name}` claim"))
}

#[then("the access token should be a valid JWT signed with RS256")]
fn token_is_valid(world: &mut AppWorld) {
    assert_signed(&access_token(world));
}

#[then(expr = "the Set-Cookie header value for {string} should be a valid JWT")]
fn cookie_is_valid(world: &mut AppWorld, name: String) {
    assert_signed(&cookie_value(world, &name));
}

#[then("the response should not set auth cookie")]
fn no_auth_cookie(world: &mut AppWorld) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        !cookies.iter().any(|cookie| cookie.starts_with(COOKIE)),
        "a cookie of the access token is set: {cookies:?}"
    );
}

#[then(expr = "the JWT should contain claim {string}")]
fn jwt_has_claim(world: &mut AppWorld, name: String) {
    drop(claim(world, &name));
}

#[then(expr = "the JWT should contain claim {string} with value {string}")]
fn jwt_claim_is(world: &mut AppWorld, name: String, value: String) {
    assert_eq!(claim(world, &name), json!(value));
}

#[then(expr = "the JWT {string} claim should contain {string}")]
fn jwt_claim_contains(world: &mut AppWorld, name: String, value: String) {
    let found = claim(world, &name);
    assert!(
        found
            .as_array()
            .is_some_and(|items| items.contains(&json!(value))),
        "{name}: {found}"
    );
}

#[then(expr = "the JWT {string} should be approximately {int} minutes after {string}")]
fn jwt_after(world: &mut AppWorld, later: String, minutes: i64, earlier: String) {
    let later = claim(world, &later).as_i64().expect("a numeric claim");
    let earlier = claim(world, &earlier).as_i64().expect("a numeric claim");
    let difference = later
        .saturating_sub(earlier)
        .saturating_sub(minutes.saturating_mul(60));
    assert!(difference.abs() <= 5, "the claims are {difference} s off");
}

#[then(expr = "the JWT {string} claim should match the user's ID")]
async fn jwt_subject_is_user(world: &mut AppWorld, name: String) {
    let id = user_id(world).await;
    assert_eq!(claim(world, &name), json!(id));
}

#[given(expr = "I store the JWT {string} claim as {string}")]
#[then(expr = "I store the JWT {string} claim as {string}")]
fn store_claim(world: &mut AppWorld, name: String, key: String) {
    let value = claim(world, &name)
        .as_str()
        .expect("a text claim")
        .to_owned();
    world.sign_in.texts.insert(key, value);
}

#[then(expr = "the JWT {string} claim should differ from {string}")]
fn claim_differs(world: &mut AppWorld, name: String, key: String) {
    let value = claim(world, &name);
    assert_ne!(
        Some(&value),
        world
            .sign_in
            .texts
            .get(&key)
            .map(|text| json!(text))
            .as_ref()
    );
}

#[given(expr = "I store the access token from the response as {string}")]
#[then(expr = "I store the access token from the response as {string}")]
fn store_token(world: &mut AppWorld, key: String) {
    let token = access_token(world);
    world.sign_in.texts.insert(key, token);
}

#[then(expr = "the access token should differ from {string}")]
fn token_differs(world: &mut AppWorld, key: String) {
    assert_ne!(Some(&access_token(world)), world.sign_in.texts.get(&key));
}

#[given("I store the pending_session_id from the response")]
#[when("I store the pending_session_id from the response")]
#[then("I store the pending_session_id from the response")]
fn store_pending(world: &mut AppWorld) {
    let pending = world
        .reply()
        .json()
        .get("pending_session_id")
        .and_then(Value::as_str)
        .expect("the response holds a pending_session_id")
        .to_owned();
    world
        .sign_in
        .texts
        .insert("pending_session_id".to_owned(), pending);
}

#[given(expr = "I store the response time as {string}")]
#[then(expr = "I store the response time as {string}")]
async fn store_time(world: &mut AppWorld, key: String) {
    let elapsed = world.fastest_of(TIMING_SAMPLES).await;
    world.sign_in.times.insert(key, elapsed);
}

#[then(expr = "the response time should be within acceptable range of {string}")]
async fn time_is_close(world: &mut AppWorld, key: String) {
    let reference = *world
        .sign_in
        .times
        .get(&key)
        .expect("a stored response time");
    let elapsed = world.fastest_of(TIMING_SAMPLES).await;
    let difference = (elapsed - reference).abs();
    let allowed = TIMING_FLOOR_MS.max(reference * 0.7);
    assert!(
        difference <= allowed,
        "the response took {elapsed} ms against {reference} ms"
    );
}

// Sessions.

async fn user_id(world: &mut AppWorld) -> String {
    let email = world.sign_in.email.clone().expect("a user of the scenario");
    sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the user exists")
}

async fn latest_session(world: &mut AppWorld) -> (String, String) {
    let id = user_id(world).await;
    sqlx::query_as(
        "SELECT ip_address, user_agent FROM auth_sessions WHERE user_id = $1 \
         AND revoked_at IS NULL ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the user has an active session")
}

#[then(expr = "no active AuthSession should exist for user {string}")]
async fn no_active_session(world: &mut AppWorld, email: String) {
    world.sign_in.email = Some(email);
    let id = user_id(world).await;
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the sessions are counted");
    assert_eq!(active, 0);
}

#[then(expr = "the AuthSession should have IP address {string}")]
async fn session_has_ip(world: &mut AppWorld, ip: String) {
    assert_eq!(latest_session(world).await.0, ip);
}

#[then(expr = "the AuthSession should have User-Agent {string}")]
async fn session_has_agent(world: &mut AppWorld, agent: String) {
    assert_eq!(latest_session(world).await.1, agent);
}

#[then("the response should set auth cookie")]
fn response_sets_auth_cookie(world: &mut AppWorld) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        cookies
            .iter()
            .any(|cookie| cookie.starts_with(&format!("{COOKIE}="))),
        "no {COOKIE} cookie was set: {cookies:?}"
    );
}
