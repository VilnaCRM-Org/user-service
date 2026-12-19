//! Steps of the profile features (`profile_changes_without_password.feature`), in the wording of
//! the PHP `UserContext` and `UserGraphQLMutationContext`: the accounts the scenarios start from,
//! the proof of a recent sign-in and of the second factor, and the first password.
//!
//! The scenario user holds the session `e2e-session` (the one its access token names). The step-up
//! of a sensitive change reads that session, so the steps write it: a recent one for "has
//! completed high-trust re-auth", an old one for "has not completed high-trust re-auth recently".
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::time::Duration;

use cucumber::{given, then, when};
use serde_json::{Value, json};
use service::bootstrap::argon2_hasher;
use shared_domain::Clock as _;
use time::OffsetDateTime;
use user_domain::credential::{PasswordHasher as _, RecoveryCodeHasher as _};
use user_domain::user::normalize_email;
use user_infrastructure::crypto::Argon2RecoveryCodeHasher;

use crate::world::{AppWorld, base_config};

/// The session that the access token of the scenario user names.
const SESSION_ID: &str = "e2e-session";
/// The recovery code that a user with two-factor authentication holds, and that the steps send as
/// the valid code.
pub(crate) const RECOVERY_CODE: &str = "ABCD-EFGH";
/// How old the session of a sign-in is that "has not completed high-trust re-auth recently".
const STALE: Duration = Duration::from_mins(10);

/// The string literal of GraphQL for `text`.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// Stores the account `id` of the signed-in principal.
pub(crate) async fn insert_user(
    world: &mut AppWorld,
    id: &str,
    password: &str,
    has_password: bool,
) {
    // The signed-in principal owns its own account; any other account gets an address of its own.
    let email = world
        .principal()
        .filter(|principal| principal.id.as_deref() == Some(id))
        .and_then(|principal| principal.email.clone())
        .unwrap_or_else(|| format!("{id}@example.com"));
    store_user(world, id, &email, password, has_password).await;
}

/// Stores the account `id` of `email`.
pub(crate) async fn insert_user_for(world: &mut AppWorld, email: &str, id: &str, password: &str) {
    store_user(world, id, email, password, true).await;
}

async fn store_user(
    world: &mut AppWorld,
    id: &str,
    email: &str,
    password: &str,
    has_password: bool,
) {
    let hash = argon2_hasher(&base_config())
        .hash(password)
        .await
        .expect("a hash");
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', $4, true, $5) \
         ON CONFLICT (id) DO UPDATE SET password = EXCLUDED.password, has_password = EXCLUDED.has_password",
    )
    .bind(id)
    .bind(email)
    .bind(normalize_email(email))
    .bind(hash)
    .bind(has_password)
    .execute(&mut world.connect().await)
    .await
    .expect("the user is stored");
}

#[given(expr = "user with id {string} and password {string} exists")]
async fn user_with_id_and_password(world: &mut AppWorld, id: String, password: String) {
    insert_user(world, &id, &password, true).await;
}

#[given(expr = "user with id {string} exists without a known password")]
async fn user_without_a_known_password(world: &mut AppWorld, id: String) {
    insert_user(world, &id, "random-never-disclosed-secret", false).await;
}

/// The id of the account of `email`.
async fn id_of(world: &mut AppWorld, email: &str) -> String {
    sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(email))
        .fetch_one(&mut world.connect().await)
        .await
        .unwrap_or_else(|_| panic!("user {email} not found"))
}

/// Stores the session of the scenario user, opened `age` ago.
async fn open_session(world: &mut AppWorld, email: &str, age: Duration) {
    let id = id_of(world, email).await;
    // The session that the access token of the signed-in user names.
    let session = world.principal().map_or_else(
        || SESSION_ID.to_owned(),
        crate::world::Principal::session_id,
    );
    let opened = world
        .fakes()
        .clock
        .now()
        .checked_sub(age)
        .expect("the session opened after the beginning of time");
    let ends = opened
        .checked_add(Duration::from_hours(24))
        .expect("the session ends before the end of time");
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at) \
         VALUES ($1, $2, '127.0.0.1', 'behat', $3, $4) \
         ON CONFLICT (id) DO UPDATE SET created_at = EXCLUDED.created_at",
    )
    .bind(session)
    .bind(id)
    .bind(OffsetDateTime::from(opened))
    .bind(OffsetDateTime::from(ends))
    .execute(&mut world.connect().await)
    .await
    .expect("the session is stored");
}

#[given(expr = "user {string} has completed high-trust re-auth within 5 minutes")]
async fn recent_sign_in(world: &mut AppWorld, email: String) {
    open_session(world, &email, Duration::from_secs(10)).await;
}

#[given(expr = "user {string} has not completed high-trust re-auth recently")]
async fn stale_sign_in(world: &mut AppWorld, email: String) {
    open_session(world, &email, STALE).await;
}

#[given(expr = "user {string} has 2FA enabled with recovery codes")]
async fn two_factor_with_recovery_codes(world: &mut AppWorld, email: String) {
    let id = id_of(world, &email).await;
    sqlx::query("UPDATE users SET two_factor_enabled = true WHERE id::text = $1")
        .bind(&id)
        .execute(&mut world.connect().await)
        .await
        .expect("the flag is stored");
    let hash = Argon2RecoveryCodeHasher::new()
        .hash(RECOVERY_CODE)
        .await
        .expect("a hash");
    sqlx::query("INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ($1, $2, $3)")
        .bind(format!("recovery-{id}"))
        .bind(&id)
        .bind(hash)
        .execute(&mut world.connect().await)
        .await
        .expect("the recovery code is stored");
    // Sensitive changes check the sign-in before the second factor.
    open_session(world, &email, Duration::from_secs(10)).await;
}

#[given(expr = "requesting to additionally return user's {word} field")]
fn additionally_return(world: &mut AppWorld, field: String) {
    world.draft.selection.push(field);
}

/// The mutation `setPasswordUser` for the account `id`, with the optional second-factor code.
fn set_password_mutation(id: &str, password: &str, code: Option<&str>) -> String {
    let code = code.map_or_else(String::new, |code| {
        format!(", twoFactorCode: {}", literal(code))
    });
    format!(
        "setPasswordUser(input: {{id: {}, newPassword: {}{code}}})",
        literal(&format!("/api/users/{id}")),
        literal(password)
    )
}

#[given(expr = "setting password {string} for user with id {string}")]
fn setting_password(world: &mut AppWorld, password: String, id: String) {
    world.draft.mutation = Some(set_password_mutation(&id, &password, None));
}

#[given(expr = "setting password {string} for user with id {string} with a valid two-factor code")]
fn setting_password_with_code(world: &mut AppWorld, password: String, id: String) {
    world.draft.mutation = Some(set_password_mutation(&id, &password, Some(RECOVERY_CODE)));
}

#[when(expr = "I execute GraphQL mutation setPasswordUser for user {string}")]
async fn executing_set_password(world: &mut AppWorld, id: String) {
    let mutation = set_password_mutation(&id, "Chosen1pass", None);
    let query = format!("mutation {{ {mutation} {{ user {{ id }} }} }}");
    world
        .send(
            "POST",
            "/api/graphql",
            Some("application/json"),
            &json!({"query": query}).to_string(),
        )
        .await;
}

/// Whether the account `id` has a password its owner knows.
async fn has_password(world: &mut AppWorld, id: &str) -> bool {
    sqlx::query_scalar("SELECT has_password FROM users WHERE id::text = $1")
        .bind(id)
        .fetch_one(&mut world.connect().await)
        .await
        .unwrap_or_else(|_| panic!("user {id} not found"))
}

#[then(expr = "user with id {string} should have a known password")]
async fn has_a_known_password(world: &mut AppWorld, id: String) {
    assert!(has_password(world, &id).await);
}

#[then(expr = "user with id {string} should have no known password")]
async fn has_no_known_password(world: &mut AppWorld, id: String) {
    assert!(!has_password(world, &id).await);
}

#[then(expr = "the stored password of user with id {string} should be {string}")]
async fn stored_password_is(world: &mut AppWorld, id: String, password: String) {
    let hash: String = sqlx::query_scalar("SELECT password FROM users WHERE id::text = $1")
        .bind(&id)
        .fetch_one(&mut world.connect().await)
        .await
        .unwrap_or_else(|_| panic!("user {id} not found"));
    assert!(
        argon2_hasher(&base_config())
            .verify(&hash, &password)
            .await
            .expect("a verdict"),
        "the stored password of {id} is not {password}"
    );
}

/// The first error of the GraphQL response.
fn first_error(world: &AppWorld) -> Value {
    world
        .reply()
        .json()
        .pointer("/errors/0")
        .cloned()
        .unwrap_or_else(|| panic!("no GraphQL error, body: {}", world.reply().body))
}

#[then(expr = "the graphql error code should be {string}")]
fn error_code_is(world: &mut AppWorld, code: String) {
    assert_eq!(
        first_error(world).pointer("/extensions/code"),
        Some(&json!(code))
    );
}

#[then(expr = "the graphql error status should be {int}")]
fn error_status_is(world: &mut AppWorld, status: u16) {
    assert_eq!(
        first_error(world).pointer("/extensions/status"),
        Some(&json!(status))
    );
}

#[then(expr = "the GraphQL response should mention {string}")]
fn response_mentions(world: &mut AppWorld, text: String) {
    assert!(
        world.reply().body.contains(&text),
        "body: {}",
        world.reply().body
    );
}

#[then("the GraphQL response should contain an authorization error")]
fn authorization_error(world: &mut AppWorld) {
    let error = first_error(world);
    let status = error.pointer("/extensions/status").and_then(Value::as_u64);
    assert!(
        matches!(status, Some(401 | 403)),
        "not an authorization error: {error}"
    );
}

#[then(expr = "mutation response user {string} should be {string}")]
fn mutation_user_field_is(world: &mut AppWorld, field: String, expected: String) {
    let reply = world.reply().json();
    let user = reply
        .pointer("/data")
        .and_then(Value::as_object)
        .and_then(|data| data.values().next())
        .and_then(|mutation| mutation.pointer("/user"))
        .unwrap_or_else(|| panic!("no user in the response: {}", world.reply().body));
    let actual = match user.get(&field) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => panic!("no field {field} in {user}"),
    };
    assert_eq!(actual, expected);
}
