//! Steps of `session_lifecycle.feature` and `cookie_security.feature`, in the PHP wording of
//! `SessionLifecycleContext`: users with several sessions, the sessions revoked by a sign-out, and
//! the cookie that a sign-out clears.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then, when};
use serde_json::json;
use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use user_domain::credential::TokenHash as _;
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Sha256TokenHash;

use crate::steps::auth::{claims, sign};
use crate::steps::sign_in::access_token;
use crate::world::AppWorld;

const PASSWORD_HASH: &str = "$2y$04$abcdefghijklmnopqrstuuYhD2uYtwXk7Pj7xwQ2uW1bq1b0cV6bK";
const COLLECTION: &str = "/api/users?page=1&itemsPerPage=10";

/// A session of a scenario user with its tokens.
#[derive(Debug, Clone)]
struct Tracked {
    session_id: String,
    access_token: String,
    refresh_token: String,
}

/// What the steps of the sessions remember between the steps of a scenario.
#[derive(Debug, Default)]
pub(crate) struct SessionScenario {
    sessions: Vec<Tracked>,
    tracked: Option<Tracked>,
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36 && text.matches('-').count() == 4
}

/// The id of the user `identifier` (an e-mail address or an id), which is stored when missing.
pub(crate) async fn user_id(world: &mut AppWorld, identifier: &str) -> String {
    let mut connection = world.connect().await;
    let found: Option<String> = if is_uuid(identifier) {
        sqlx::query_scalar("SELECT id::text FROM users WHERE id = $1::uuid")
            .bind(identifier)
            .fetch_optional(&mut connection)
            .await
    } else {
        sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
            .bind(normalize_email(identifier))
            .fetch_optional(&mut connection)
            .await
    }
    .expect("the user is read");
    if let Some(id) = found {
        return id;
    }
    let id = if is_uuid(identifier) {
        identifier.to_owned()
    } else {
        UuidV7Generator.generate().to_string()
    };
    let email = if is_uuid(identifier) {
        format!("{identifier}@test.com")
    } else {
        identifier.to_owned()
    };
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', $4, true, true)",
    )
    .bind(&id)
    .bind(&email)
    .bind(normalize_email(&email))
    .bind(PASSWORD_HASH)
    .execute(&mut connection)
    .await
    .expect("the user is stored");
    id
}

/// Stores `count` active sessions of `user`, each with a refresh token, as the PHP context does.
async fn open_sessions(world: &mut AppWorld, user: &str, count: usize) -> Vec<Tracked> {
    let now = i64::try_from(world.now()).expect("a time in range");
    let mut opened = Vec::new();
    for _ in 0..count {
        let session_id = UuidV7Generator.generate().to_string();
        let secret = format!(
            "{}{}",
            UuidV7Generator.generate(),
            UuidV7Generator.generate()
        );
        let mut connection = world.connect().await;
        sqlx::query(
            "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at, remember_me) \
             VALUES ($1, $2, '127.0.0.1', 'BehatSessionLifecycleContext', to_timestamp($3::bigint), \
             to_timestamp($4::bigint), false)",
        )
        .bind(&session_id)
        .bind(user)
        .bind(now.saturating_sub(60))
        .bind(now.saturating_add(840))
        .execute(&mut connection)
        .await
        .expect("the session is stored");
        sqlx::query(
            "INSERT INTO auth_refresh_tokens (id, session_id, user_id, token_hash, expires_at) \
             VALUES ($1, $2, $3, $4, to_timestamp($5::bigint))",
        )
        .bind(UuidV7Generator.generate().to_string())
        .bind(&session_id)
        .bind(user)
        .bind(Sha256TokenHash::new().digest(&secret))
        .bind(now.saturating_add(30 * 24 * 3_600))
        .execute(&mut connection)
        .await
        .expect("the refresh token is stored");
        opened.push(Tracked {
            access_token: sign(&claims(user, &session_id, &["ROLE_USER"], world.now())),
            refresh_token: secret,
            session_id,
        });
    }
    opened
}

fn track(world: &mut AppWorld, tracked: Tracked) {
    world.present_authorization(format!("Bearer {}", tracked.access_token));
    world.session.tracked = Some(tracked);
}

fn tracked(world: &AppWorld) -> Tracked {
    world
        .session
        .tracked
        .clone()
        .expect("a step tracked a session")
}

/// The refresh token of session `number`.
pub(crate) fn session_refresh_token(world: &AppWorld, number: usize) -> String {
    session_at(world, number).refresh_token
}

fn session_at(world: &AppWorld, number: usize) -> Tracked {
    number
        .checked_sub(1)
        .and_then(|index| world.session.sessions.get(index))
        .cloned()
        .unwrap_or_else(|| panic!("Session {number} does not exist."))
}

// Sessions of a user.

#[given(expr = "user {string} has {int} active sessions")]
#[given(expr = "user {string} has {int} active sessions with refresh tokens")]
async fn user_has_sessions(world: &mut AppWorld, identifier: String, count: usize) {
    let user = user_id(world, &identifier).await;
    world.session.sessions = open_sessions(world, &user, count).await;
}

#[given(expr = "I am authenticated as user {string} with a tracked session")]
async fn authenticated_with_tracked_session(world: &mut AppWorld, email: String) {
    let user = user_id(world, &email).await;
    let opened = open_sessions(world, &user, 1).await.remove(0);
    track(world, opened);
}

#[given(expr = "I am authenticated on session {int} for user {string}")]
async fn authenticated_on_session(world: &mut AppWorld, number: usize, identifier: String) {
    assert!(!identifier.is_empty(), "the step names a user");
    // The signed-in user is confirmed: a second factor is set up only on a confirmed account.
    sqlx::query("UPDATE users SET confirmed = true WHERE normalized_email = $1")
        .bind(normalize_email(&identifier))
        .execute(&mut world.connect().await)
        .await
        .expect("the account is confirmed");
    let session = session_at(world, number);
    track(world, session);
}

#[given(expr = "I am authenticated as user {string} on device {int}")]
async fn authenticated_on_device(world: &mut AppWorld, identifier: String, number: usize) {
    authenticated_on_session(world, number, identifier).await;
}

// Tokens.

#[when("I attempt to use the revoked session's refresh token")]
async fn use_revoked_refresh_token(world: &mut AppWorld) {
    let token = tracked(world).refresh_token;
    world.set_request_body(json!({ "refreshToken": token }).to_string());
    world.send("POST", "/api/token", None, "").await;
}

#[when("I attempt to use the revoked session's access token")]
async fn use_revoked_access_token(world: &mut AppWorld) {
    let token = tracked(world).access_token;
    world.present_authorization(format!("Bearer {token}"));
    world.send("GET", COLLECTION, None, "").await;
}

#[when(expr = "I use session {int}'s refresh token")]
#[when(expr = "I attempt to use session {int}'s refresh token")]
async fn use_session_refresh_token(world: &mut AppWorld, number: usize) {
    let token = session_at(world, number).refresh_token;
    world.set_request_body(json!({ "refreshToken": token }).to_string());
    world.send("POST", "/api/token", None, "").await;
}

#[given("I store the access token from the response")]
#[then("I store the access token from the response")]
fn store_access_token(world: &mut AppWorld) {
    let token = access_token(world);
    world.sign_in.texts.insert("stored".to_owned(), token);
}

#[given("I am authenticated with the stored access token")]
fn authenticated_with_stored(world: &mut AppWorld) {
    let token = world
        .sign_in
        .texts
        .get("stored")
        .cloned()
        .expect("an access token was stored");
    world.present_authorization(format!("Bearer {token}"));
}

#[given(expr = "I am authenticated with stored access token {string}")]
fn authenticated_with_stored_as(world: &mut AppWorld, key: String) {
    let token = world
        .sign_in
        .texts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| panic!("no access token is stored as `{key}`"));
    world.present_authorization(format!("Bearer {token}"));
}

#[then(expr = "stored access token {string} should still be valid")]
async fn stored_token_still_valid(world: &mut AppWorld, key: String) {
    let token = world
        .sign_in
        .texts
        .get(&key)
        .cloned()
        .unwrap_or_else(|| panic!("no access token is stored as `{key}`"));
    world.present_authorization(format!("Bearer {token}"));
    world.send("GET", COLLECTION, None, "").await;
    assert_eq!(
        world.reply().status,
        200,
        "the stored token was refused: {}",
        world.reply().body
    );
}

// Revoked sessions.

async fn assert_revoked(world: &mut AppWorld, number: usize) {
    let session = session_at(world, number);
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM auth_sessions WHERE id = $1")
            .bind(&session.session_id)
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the session exists");
    assert!(revoked, "Session {number} should be revoked.");
}

#[then(expr = "all {int} sessions should be revoked")]
async fn all_revoked(world: &mut AppWorld, count: usize) {
    for number in 1..=count {
        assert_revoked(world, number).await;
    }
}

#[given(expr = "session {int} should be revoked")]
#[then(expr = "session {int} should be revoked")]
async fn one_revoked(world: &mut AppWorld, number: usize) {
    assert_revoked(world, number).await;
}

#[given(expr = "sessions on devices {int} and {int} should be revoked")]
#[then(expr = "sessions on devices {int} and {int} should be revoked")]
async fn two_revoked(world: &mut AppWorld, first: usize, second: usize) {
    assert_revoked(world, first).await;
    assert_revoked(world, second).await;
}

/// Whether the session `number` is revoked.
async fn is_revoked(world: &mut AppWorld, session_id: &str) -> bool {
    sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM auth_sessions WHERE id = $1")
        .bind(session_id)
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the session exists")
}

#[then(expr = "session {int} should remain valid")]
async fn one_remains_valid(world: &mut AppWorld, number: usize) {
    let session = session_at(world, number);
    assert!(
        !is_revoked(world, &session.session_id).await,
        "Session {number} should remain valid."
    );
}

#[then("the current session should remain valid")]
async fn current_remains_valid(world: &mut AppWorld) {
    let session = tracked(world);
    assert!(
        !is_revoked(world, &session.session_id).await,
        "The current session should remain valid."
    );
}

#[then(expr = "session {int} refresh tokens should be revoked")]
async fn refresh_tokens_revoked(world: &mut AppWorld, number: usize) {
    let session = session_at(world, number);
    let unrevoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_refresh_tokens WHERE session_id = $1 AND revoked_at IS NULL",
    )
    .bind(&session.session_id)
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the refresh tokens are readable");
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_refresh_tokens WHERE session_id = $1")
            .bind(&session.session_id)
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the refresh tokens are readable");
    assert!(total > 0, "Session {number} has no refresh token.");
    assert_eq!(unrevoked, 0, "Session {number} has refresh tokens left.");
}

// The answer.

#[then(expr = "the Set-Cookie header should clear {string} with Max-Age=0")]
fn cookie_cleared(world: &mut AppWorld, name: String) {
    let cookies = world.reply().header_values("set-cookie");
    assert!(
        cookies
            .iter()
            .any(|cookie| cookie.starts_with(&format!("{name}=")) && cookie.contains("Max-Age=0")),
        "no Set-Cookie clears `{name}`: {cookies:?}"
    );
}

#[then("the response body should be empty")]
fn body_empty(world: &mut AppWorld) {
    assert_eq!(world.reply().body, "");
}
