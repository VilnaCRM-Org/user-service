//! Steps that `session_lifecycle.feature`, `token_refresh.feature`, `cookie_security.feature` and
//! `password_reset_auth_integration.feature` need beyond the sessions and the token exchange: the
//! refresh token of a numbered session, the status of an earlier answer and the cookie of the
//! sign-in compared to its body.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then};
use serde_json::{Value, json};

use crate::steps::session::{session_refresh_token, user_id};
use crate::world::AppWorld;

/// The key under which the refresh token of session `number` is remembered.
fn session_key(number: usize) -> String {
    format!("session_refresh_token_{number}")
}

#[given(expr = "I store session {int}'s refresh token")]
fn store_session_refresh_token(world: &mut AppWorld, number: usize) {
    let token = session_refresh_token(world, number);
    world.sign_in.texts.insert(session_key(number), token);
}

#[given(expr = "submitting session {int}'s stored refresh token to exchange")]
fn submit_stored_session_refresh_token(world: &mut AppWorld, number: usize) {
    let token = world
        .sign_in
        .texts
        .get(&session_key(number))
        .cloned()
        .unwrap_or_else(|| panic!("no refresh token of session {number} is stored"));
    world.set_request_body(json!({ "refreshToken": token }).to_string());
}

#[then(expr = "all {int} sessions for user {string} should be revoked")]
async fn all_sessions_of_user_revoked(world: &mut AppWorld, count: i64, identifier: String) {
    let user = user_id(world, &identifier).await;
    let (total, revoked): (i64, i64) =
        sqlx::query_as("SELECT count(*), count(revoked_at) FROM auth_sessions WHERE user_id = $1")
            .bind(&user)
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the sessions are readable");
    assert_eq!(total, count, "the user has {total} sessions, not {count}");
    assert_eq!(revoked, total, "{revoked} of {total} sessions are revoked");
}

#[given(expr = "I store the response status as {string}")]
#[then(expr = "I store the response status as {string}")]
fn store_status(world: &mut AppWorld, key: String) {
    let status = world.reply().status;
    world.sign_in.texts.insert(key, status.to_string());
}

#[then(expr = "the response status code should match {string}")]
fn status_matches(world: &mut AppWorld, key: String) {
    let stored = world
        .sign_in
        .texts
        .get(&key)
        .unwrap_or_else(|| panic!("no status is stored as `{key}`"));
    assert_eq!(&world.reply().status.to_string(), stored);
}

#[then(expr = "the {string} cookie JWT should match the {string} in the response body")]
fn cookie_matches_body(world: &mut AppWorld, cookie: String, field: String) {
    let prefix = format!("{cookie}=");
    let value = world
        .reply()
        .header_values("set-cookie")
        .into_iter()
        .find_map(|header| header.strip_prefix(&prefix))
        .and_then(|rest| rest.split(';').next())
        .unwrap_or_else(|| panic!("no Set-Cookie sets `{cookie}`"))
        .to_owned();
    let body = world.reply().json();
    let expected = body
        .get(&field)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the body holds no `{field}`: {}", world.reply().body));
    assert_eq!(value, expected);
}
