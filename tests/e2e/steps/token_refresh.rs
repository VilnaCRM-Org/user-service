//! Steps of `token_refresh.feature`, in the PHP wording of `TokenRefreshRequestContext`,
//! `TokenResponseContext` and `SignInJwtAssertionContext`.
//!
//! The PHP features continue a `Given` or a `Then` with `And`, which cucumber types after the
//! keyword before it: the steps that appear after both keywords are registered for both.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::collections::HashMap;

use cucumber::{given, then, when};
use serde_json::{Value, json};
use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use user_domain::credential::TokenHash as _;
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Sha256TokenHash;

use crate::steps::auth::{claims, sign};
use crate::steps::sign_in::{access_token, assert_signed, claim, claims_of};
use crate::world::AppWorld;

/// The password of the users that `user ... has signed in and received tokens` signs in.
const PASSWORD: &str = "passWORD1";
/// How long the session of a token that a step issues itself lasts.
const SESSION_SECONDS: i64 = 15 * 60;

/// What the steps of the token refresh remember between the steps of a scenario.
#[derive(Debug, Default)]
pub(crate) struct TokenRefreshScenario {
    email: Option<String>,
    access_token: Option<String>,
    refresh_token: Option<String>,
    original_refresh_token: Option<String>,
    rotated_refresh_token: Option<String>,
    submitted_refresh_token: Option<String>,
    stored_refresh_tokens: HashMap<String, String>,
    original_claims: HashMap<String, Value>,
}

fn digest(token: &str) -> String {
    Sha256TokenHash::new().digest(token)
}

fn required(value: Option<&str>, what: &str) -> String {
    value.map_or_else(
        || panic!("`{what}` was not set by an earlier step"),
        str::to_owned,
    )
}

/// Puts the refresh token into the body of the next request.
fn submit(world: &mut AppWorld, token: &str) {
    world.token_refresh.submitted_refresh_token = Some(token.to_owned());
    world.set_request_body(json!({ "refreshToken": token }).to_string());
}

fn field(world: &AppWorld, name: &str) -> String {
    world
        .reply()
        .json()
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the response holds no `{name}`: {}", world.reply().body))
        .to_owned()
}

fn store_exchanged(world: &mut AppWorld, key: &str) {
    let refresh = field(world, "refresh_token");
    let access = field(world, "access_token");
    let state = &mut world.token_refresh;
    state.refresh_token = Some(refresh.clone());
    state.access_token = Some(access);
    state
        .stored_refresh_tokens
        .insert(key.to_owned(), refresh.clone());
    state
        .stored_refresh_tokens
        .insert("default".to_owned(), refresh.clone());
    if key == "new" || !state.stored_refresh_tokens.contains_key("new") {
        state
            .stored_refresh_tokens
            .insert("new".to_owned(), refresh);
    }
}

/// Exchanges `token` through the application, which must answer 200, and stores the new tokens.
async fn exchange_and_store(world: &mut AppWorld, token: &str, key: &str) {
    // The scenario clock stands still: a second apart keeps one rotation later than the one before.
    world
        .fakes()
        .clock
        .advance(std::time::Duration::from_secs(1));
    submit(world, token);
    world.send("POST", "/api/token", None, "").await;
    assert_eq!(
        world.reply().status,
        200,
        "the exchange failed: {}",
        world.reply().body
    );
    store_exchanged(world, key);
}

async fn user_id(world: &mut AppWorld, email: &str) -> String {
    sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(email))
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the user exists")
}

/// A session and a refresh token that end `refresh_expires_in` seconds from now (before now when
/// negative), written to the database as the PHP step writes them to its repositories.
async fn issue_refresh_token(world: &mut AppWorld, email: &str, refresh_expires_in: i64) {
    let now = i64::try_from(world.now()).expect("a time in range");
    let user = user_id(world, email).await;
    let session = UuidV7Generator.generate().to_string();
    let secret = format!(
        "{}{}",
        UuidV7Generator.generate(),
        UuidV7Generator.generate()
    );
    let mut connection = world.connect().await;
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at, remember_me) \
         VALUES ($1, $2, '127.0.0.1', 'BehatTokenRefreshContext', to_timestamp($3::bigint), \
         to_timestamp($4::bigint), false)",
    )
    .bind(&session)
    .bind(&user)
    .bind(now.saturating_sub(60))
    .bind(now.saturating_sub(60).saturating_add(SESSION_SECONDS))
    .execute(&mut connection)
    .await
    .expect("the session is stored");
    sqlx::query(
        "INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, expires_at) \
         VALUES ($1, $2, $3, $4, to_timestamp($5::bigint))",
    )
    .bind(UuidV7Generator.generate().to_string())
    .bind(&session)
    .bind(&user)
    .bind(digest(&secret))
    .bind(now.saturating_add(refresh_expires_in))
    .execute(&mut connection)
    .await
    .expect("the refresh token is stored");
    let access = sign(&claims(&user, &session, &["ROLE_USER"], world.now()));
    let state = &mut world.token_refresh;
    state.email = Some(email.to_owned());
    state.access_token = Some(access);
    state.refresh_token = Some(secret.clone());
    state.original_refresh_token = Some(secret.clone());
    state.stored_refresh_tokens = HashMap::from([("default".to_owned(), secret)]);
}

// Tokens of a user.

#[given(expr = "user {string} has signed in and received tokens")]
async fn signed_in(world: &mut AppWorld, email: String) {
    world.set_request_body(json!({"email": email, "password": PASSWORD}).to_string());
    world.send("POST", "/api/signin", None, "").await;
    assert_eq!(
        world.reply().status,
        200,
        "the sign-in failed: {}",
        world.reply().body
    );
    let (refresh, access) = (field(world, "refresh_token"), field(world, "access_token"));
    let state = &mut world.token_refresh;
    state.email = Some(email);
    state.access_token = Some(access);
    state.refresh_token = Some(refresh.clone());
    state.original_refresh_token = Some(refresh.clone());
    state.stored_refresh_tokens = HashMap::from([("default".to_owned(), refresh)]);
}

#[given(expr = "user {string} has an expired refresh token")]
async fn expired_token(world: &mut AppWorld, email: String) {
    issue_refresh_token(world, &email, -60).await;
}

#[given(expr = "user {string} has a revoked refresh token")]
async fn revoked_token(world: &mut AppWorld, email: String) {
    issue_refresh_token(world, &email, 30 * 24 * 3_600).await;
    let token = required(world.token_refresh.refresh_token.as_deref(), "refreshToken");
    let now = i64::try_from(world.now()).expect("a time in range");
    sqlx::query(
        "UPDATE auth_refresh_tokens SET revoked_at = to_timestamp($1::bigint) \
         WHERE token_hash = $2",
    )
    .bind(now)
    .bind(digest(&token))
    .execute(&mut world.connect().await)
    .await
    .expect("the token is revoked");
}

#[given("I am authenticated with the access token")]
fn authenticated_with_access_token(world: &mut AppWorld) {
    let token = required(world.token_refresh.access_token.as_deref(), "accessToken");
    world.present_authorization(format!("Bearer {token}"));
}

// What to submit.

#[given("submitting the refresh token to exchange")]
pub(crate) fn submitting_current(world: &mut AppWorld) {
    let token = required(world.token_refresh.refresh_token.as_deref(), "refreshToken");
    submit(world, &token);
}

#[given("submitting the stored refresh token to exchange")]
fn submitting_stored(world: &mut AppWorld) {
    let token = world
        .token_refresh
        .stored_refresh_tokens
        .get("default")
        .cloned()
        .expect("No stored refresh token found.");
    submit(world, &token);
}

#[given("submitting the new stored refresh token to exchange")]
#[given("submitting the new refresh token to exchange")]
fn submitting_new(world: &mut AppWorld) {
    let token = world
        .token_refresh
        .stored_refresh_tokens
        .get("new")
        .cloned()
        .expect("No stored new refresh token found.");
    submit(world, &token);
}

#[given(expr = "submitting the refresh token stored as {string} to exchange")]
#[when(expr = "submitting the refresh token stored as {string} to exchange")]
fn submitting_stored_as(world: &mut AppWorld, key: String) {
    let token = world
        .token_refresh
        .stored_refresh_tokens
        .get(&key)
        .cloned()
        .unwrap_or_else(|| panic!("no refresh token is stored as `{key}`"));
    submit(world, &token);
}

#[given("submitting the expired refresh token to exchange")]
#[given("submitting the revoked refresh token to exchange")]
#[given("submitting the original refresh token to exchange")]
#[given("submitting the same original refresh token again within the grace window")]
#[given(expr = r"the original refresh token is submitted \(theft attempt\)")]
fn submitting_original(world: &mut AppWorld) {
    let state = &world.token_refresh;
    let token = state
        .original_refresh_token
        .clone()
        .or_else(|| state.refresh_token.clone())
        .expect("an original refresh token");
    submit(world, &token);
}

#[given(expr = "submitting refresh token {string}")]
fn submitting_text(world: &mut AppWorld, token: String) {
    submit(world, &token);
}

#[given("submitting the rotated refresh token to exchange")]
fn submitting_rotated(world: &mut AppWorld) {
    let token = required(
        world.token_refresh.rotated_refresh_token.as_deref(),
        "rotatedRefreshToken",
    );
    submit(world, &token);
}

// Rotations that a scenario sets up.

async fn rotate_original(world: &mut AppWorld, key: &str) -> String {
    let state = &world.token_refresh;
    let original = state
        .original_refresh_token
        .clone()
        .or_else(|| state.refresh_token.clone())
        .expect("an original refresh token");
    exchange_and_store(world, &original, key).await;
    original
}

#[given("the refresh token has been rotated within the grace window")]
#[given("the refresh token has been rotated to token B within the grace window")]
async fn rotated_within_grace(world: &mut AppWorld) {
    let original = rotate_original(world, "tokenB").await;
    world.token_refresh.rotated_refresh_token = Some(original);
}

#[given("the refresh token has been rotated to token B")]
async fn rotated_to_b(world: &mut AppWorld) {
    rotate_original(world, "tokenB").await;
}

#[given("token B has been rotated to token C")]
async fn b_rotated_to_c(world: &mut AppWorld) {
    let token = world
        .token_refresh
        .stored_refresh_tokens
        .get("tokenB")
        .cloned()
        .expect("token B is stored");
    exchange_and_store(world, &token, "tokenC").await;
}

#[given("the refresh token has been rotated and grace reuse has been consumed")]
async fn grace_consumed(world: &mut AppWorld) {
    let original = required(world.token_refresh.refresh_token.as_deref(), "refreshToken");
    exchange_and_store(world, &original, "new").await;
    exchange_and_store(world, &original, "new").await;
    world.token_refresh.rotated_refresh_token = Some(original);
}

#[given("the refresh token has been rotated and the grace window has expired")]
async fn grace_expired(world: &mut AppWorld) {
    let original = required(world.token_refresh.refresh_token.as_deref(), "refreshToken");
    exchange_and_store(world, &original, "new").await;
    let rotated_at = i64::try_from(world.now().saturating_sub(120)).expect("a time in range");
    sqlx::query(
        "UPDATE auth_refresh_tokens SET rotated_at = to_timestamp($1::bigint) \
         WHERE token_hash = $2",
    )
    .bind(rotated_at)
    .bind(digest(&original))
    .execute(&mut world.connect().await)
    .await
    .expect("the rotation is moved back");
    world.token_refresh.rotated_refresh_token = Some(original);
}

// What to remember from a response.

#[given("I store the refresh token")]
#[given("I store the refresh token from the response")]
#[then("I store the refresh token")]
#[then("I store the refresh token from the response")]
fn store_refresh(world: &mut AppWorld) {
    let token = field(world, "refresh_token");
    world.token_refresh.refresh_token = Some(token.clone());
    world.token_refresh.stored_refresh_tokens = HashMap::from([("default".to_owned(), token)]);
}

#[given(expr = "I store the refresh token as {string}")]
#[then(expr = "I store the refresh token as {string}")]
fn store_refresh_as(world: &mut AppWorld, key: String) {
    let token = field(world, "refresh_token");
    world.token_refresh.refresh_token = Some(token.clone());
    let stored = &mut world.token_refresh.stored_refresh_tokens;
    stored.insert(key, token.clone());
    stored.insert("default".to_owned(), token);
}

#[given("I store the new refresh token")]
#[given("I store the new refresh token from the response")]
#[then("I store the new refresh token")]
#[then("I store the new refresh token from the response")]
fn store_new_refresh(world: &mut AppWorld) {
    let token = field(world, "refresh_token");
    world.token_refresh.refresh_token = Some(token.clone());
    let stored = &mut world.token_refresh.stored_refresh_tokens;
    stored.insert("new".to_owned(), token.clone());
    stored.insert("default".to_owned(), token);
}

fn original_access_token(world: &AppWorld) -> String {
    world
        .token_refresh
        .access_token
        .clone()
        .unwrap_or_else(|| access_token(world))
}

#[given("I store the original JWT claims")]
#[then("I store the original JWT claims")]
fn store_original_claims(world: &mut AppWorld) {
    let claims = claims_of(&original_access_token(world));
    let object = claims.as_object().expect("the claims are an object");
    world.token_refresh.original_claims = object
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
}

#[given(expr = "I store the original JWT {string} claim")]
#[then(expr = "I store the original JWT {string} claim")]
fn store_original_claim(world: &mut AppWorld, name: String) {
    let claims = claims_of(&original_access_token(world));
    let value = claims
        .get(&name)
        .cloned()
        .unwrap_or_else(|| panic!("the token has no `{name}` claim"));
    world.token_refresh.original_claims.insert(name, value);
}

// What to check.

#[then("the new access token should be a valid JWT")]
fn new_token_is_valid(world: &mut AppWorld) {
    assert_signed(&access_token(world));
}

#[then("the new refresh token should differ from the original")]
fn new_refresh_differs(world: &mut AppWorld) {
    let original = required(
        world.token_refresh.original_refresh_token.as_deref(),
        "originalRefreshToken",
    );
    assert_ne!(field(world, "refresh_token"), original);
}

#[then(expr = "the new access token JWT should contain claim {string}")]
fn new_jwt_has_claim(world: &mut AppWorld, name: String) {
    drop(claim(world, &name));
}

#[then(expr = "the new access token JWT should contain claim {string} with value {string}")]
fn new_jwt_claim_is(world: &mut AppWorld, name: String, value: String) {
    assert_eq!(claim(world, &name), json!(value));
}

#[then(expr = "the new access token JWT {string} should contain {string}")]
fn new_jwt_claim_contains(world: &mut AppWorld, name: String, value: String) {
    let found = claim(world, &name);
    assert!(
        found
            .as_array()
            .is_some_and(|items| items.contains(&json!(value))),
        "{name}: {found}"
    );
}

#[then(
    expr = "the new access token JWT {string} should be approximately {int} minutes after {string}"
)]
fn new_jwt_after(world: &mut AppWorld, later: String, minutes: i64, earlier: String) {
    let later = claim(world, &later).as_i64().expect("a numeric claim");
    let earlier = claim(world, &earlier).as_i64().expect("a numeric claim");
    let difference = later
        .saturating_sub(earlier)
        .saturating_sub(minutes.saturating_mul(60));
    assert!(difference.abs() <= 5, "the claims are {difference} s off");
}

fn original_claim(world: &AppWorld, name: &str) -> Value {
    world
        .token_refresh
        .original_claims
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("the original `{name}` claim was not stored"))
}

#[then(expr = "the new access token JWT {string} should differ from the original")]
fn new_jwt_differs(world: &mut AppWorld, name: String) {
    assert_ne!(claim(world, &name), original_claim(world, &name));
}

#[then(expr = "the new access token JWT {string} should match the original")]
fn new_jwt_matches(world: &mut AppWorld, name: String) {
    assert_eq!(claim(world, &name), original_claim(world, &name));
}

async fn token_row(world: &mut AppWorld, token: &str) -> (bool, bool, String) {
    sqlx::query_as(
        "SELECT rotated_at IS NOT NULL, revoked_at IS NOT NULL, session_id \
         FROM auth_refresh_tokens WHERE token_hash = $1",
    )
    .bind(digest(token))
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the refresh token is stored")
}

/// The first of the remembered tokens that is set.
fn scenario_token(candidates: &[&Option<String>]) -> String {
    candidates
        .iter()
        .find_map(|candidate| candidate.as_deref().filter(|token| !token.is_empty()))
        .expect("No refresh token value found in scenario state.")
        .to_owned()
}

#[then("the old refresh token should be marked as rotated")]
async fn old_token_is_rotated(world: &mut AppWorld) {
    let state = &world.token_refresh;
    let token = scenario_token(&[
        &state.original_refresh_token,
        &state.rotated_refresh_token,
        &state.submitted_refresh_token,
    ]);
    assert!(token_row(world, &token).await.0, "the token is not rotated");
}

#[then("the entire session should be revoked")]
async fn session_is_revoked(world: &mut AppWorld) {
    let state = &world.token_refresh;
    let token = scenario_token(&[
        &state.rotated_refresh_token,
        &state.submitted_refresh_token,
        &state.original_refresh_token,
    ]);
    let session = token_row(world, &token).await.2;
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM auth_sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the session is stored");
    assert!(revoked, "the session is not revoked");
}

#[then("a CRITICAL-level audit log should be emitted for refresh token theft")]
async fn theft_is_logged(world: &mut AppWorld) {
    // The PHP step asserts the 401 and the revoked session; the event itself is asserted by the
    // unit tests of the handler (`TokenRefreshReuse` with the reason) and the writer.
    assert_eq!(world.reply().status, 401);
    session_is_revoked(world).await;
}

async fn assert_stored_token_revoked(world: &mut AppWorld, key: &str) {
    let token = world
        .token_refresh
        .stored_refresh_tokens
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("no refresh token is stored as `{key}`"));
    assert!(token_row(world, &token).await.1, "`{key}` is not revoked");
}

#[then("token B should be revoked")]
async fn token_b_revoked(world: &mut AppWorld) {
    assert_stored_token_revoked(world, "tokenB").await;
}

#[then("token C should be revoked")]
async fn token_c_revoked(world: &mut AppWorld) {
    assert_stored_token_revoked(world, "tokenC").await;
}

#[then(expr = "the response should not contain the stored {string} value")]
fn response_lacks_stored_value(world: &mut AppWorld, key: String) {
    let value = world
        .token_refresh
        .stored_refresh_tokens
        .get(&key)
        .cloned()
        .unwrap_or_else(|| panic!("nothing is stored as `{key}`"));
    assert!(
        !world.reply().body.contains(&value),
        "the response holds the stored `{key}` value"
    );
}
