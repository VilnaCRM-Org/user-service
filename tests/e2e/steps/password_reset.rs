//! Steps of the password-reset features (`password_reset.feature`, `graphql_password_reset.feature`),
//! in the wording of the PHP `UserPasswordResetRequestContext`, `UserContext` and
//! `UserGraphQLMutationContext`.
//!
//! The PHP suite read the plaintext token from the event that the request dispatched; here the
//! token is made by the step itself (`password reset token exists for user`) and only its digest
//! reaches the database, as in the service.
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
use shared_domain::Clock as _;
use shared_domain::Uuid;
use sqlx::Row as _;
use user_domain::credential::{TokenGenerator as _, TokenHash as _};
use user_domain::password_reset::PasswordResetToken;
use user_domain::user::normalize_email;
use user_infrastructure::crypto::{RandomTokenGenerator, Sha256TokenHash};
use user_infrastructure::persistence::password_reset_tokens::insert;

use crate::world::AppWorld;

/// How many random bytes a token of the steps has, as `PASSWORD_RESET_TOKEN_LENGTH` by default.
const TOKEN_BYTES: usize = 32;

/// What the steps of a scenario have said about the reset token so far.
#[derive(Debug, Default)]
pub(crate) struct PasswordResetScenario {
    /// The plaintext token that `password reset token exists for user` made last.
    token: Option<String>,
}

#[given(expr = "requesting password reset for email {string}")]
fn requesting_password_reset(world: &mut AppWorld, email: String) {
    world.draft.body = Some(json!({ "email": email }).to_string());
}

#[given(expr = "requesting password reset confirm with token {string} and password {string}")]
#[given(expr = "confirming password reset with token {string} and password {string}")]
fn confirming_with_token(world: &mut AppWorld, token: String, password: String) {
    world.draft.body = Some(json!({"token": token, "newPassword": password}).to_string());
}

#[given(expr = "confirming password reset with valid token and password {string}")]
#[given(expr = "I confirm the password reset with the received token and new password {string}")]
fn confirming_with_valid_token(world: &mut AppWorld, password: String) {
    let token = world
        .password_reset
        .token
        .clone()
        .expect("a step made a reset token first");
    world.draft.body = Some(json!({"token": token, "newPassword": password}).to_string());
}

#[given(expr = "password reset token exists for user {string}")]
async fn token_exists_for_user(world: &mut AppWorld, email: String) {
    let mut connection = world.connect().await;
    let user_id: String = sqlx::query("SELECT id::text AS id FROM users WHERE email = $1")
        .bind(normalize_email(&email))
        .fetch_one(&mut connection)
        .await
        .unwrap_or_else(|_| panic!("User with email {email} not found"))
        .get("id");
    let plain = RandomTokenGenerator::new().generate(TOKEN_BYTES);
    let digest = Sha256TokenHash::new().digest(&plain);
    let now = world.fakes().clock.now();
    let token = PasswordResetToken::issue(
        digest,
        Uuid::parse(&user_id).expect("the user id is a UUID"),
        now,
        std::time::Duration::from_hours(1),
    );
    insert(&mut connection, &token)
        .await
        .expect("the token is stored");
    world.password_reset.token = Some(plain);
}

/// The string literal of GraphQL for `text`.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

#[given(expr = "requesting password reset for {string} via graphQL")]
fn requesting_password_reset_via_graphql(world: &mut AppWorld, email: String) {
    world.draft.mutation = Some(format!(
        "requestPasswordResetUser(input: {{email: {}}})",
        literal(&email)
    ));
    world.draft.selection = vec!["id".to_owned()];
}

#[given(
    expr = "confirming password reset with token {string} and new password {string} via graphQL"
)]
fn confirming_with_token_via_graphql(world: &mut AppWorld, token: String, password: String) {
    world.draft.mutation = Some(format!(
        "confirmPasswordResetUser(input: {{token: {}, newPassword: {}}})",
        literal(&token),
        literal(&password)
    ));
    world.draft.selection = vec!["id".to_owned()];
}

#[given(expr = "confirming password reset with valid token and new password {string} via graphQL")]
fn confirming_with_valid_token_via_graphql(world: &mut AppWorld, password: String) {
    let token = world
        .password_reset
        .token
        .clone()
        .expect("a step made a reset token first");
    world.draft.mutation = Some(format!(
        "confirmPasswordResetUser(input: {{token: {}, newPassword: {}}})",
        literal(&token),
        literal(&password)
    ));
    world.draft.selection = vec!["id".to_owned()];
}

#[then("graphQL password reset mutation should succeed")]
fn graphql_password_reset_succeeds(world: &mut AppWorld) {
    let json = world.reply().json();
    let data = json
        .get("data")
        .unwrap_or_else(|| panic!("GraphQL response: {}", world.reply().body));
    let payload = data
        .as_object()
        .and_then(|fields| fields.values().next())
        .unwrap_or_else(|| panic!("no mutation data in {}", world.reply().body));
    assert!(
        payload.get("user").is_some_and(Value::is_null),
        "Password reset mutations should return an empty payload for security: {}",
        world.reply().body
    );
}
