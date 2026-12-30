//! Registration steps, in the wording of the PHP `UserRequestContext`, `UserResponseContext` and
//! `UserGraphQLMutationContext`: the `Given` steps put the request together in the draft of the
//! world and the `When` step of the feature sends it.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::world::AppWorld;

/// The password of a user that a step creates without naming one.
const DEFAULT_PASSWORD: &str = "Passw0rd1";

/// The initials of a user that a step creates without naming them.
const DEFAULT_INITIALS: &str = "TU";

#[given(expr = "creating user with email {string}, initials {string}, password {string}")]
fn creating_user(world: &mut AppWorld, email: String, initials: String, password: String) {
    world.draft.body =
        Some(json!({"email": email, "initials": initials, "password": password}).to_string());
}

/// Adds `user` to the `users` list of the batch body that "sending a batch of users" started.
fn add_to_batch(world: &mut AppWorld, user: Value) {
    let text = world
        .draft
        .body
        .as_deref()
        .expect("`sending a batch of users` comes first");
    let mut body: Value = serde_json::from_str(text).expect("the draft body is JSON");
    body.get_mut("users")
        .and_then(Value::as_array_mut)
        .expect("the draft body is a batch")
        .push(user);
    world.draft.body = Some(body.to_string());
}

#[given("sending a batch of users")]
fn sending_a_batch_of_users(world: &mut AppWorld) {
    world.draft.body = Some(json!({"users": []}).to_string());
}

#[given(expr = "with user with email {string}, initials {string}, password {string}")]
fn with_user_in_batch(world: &mut AppWorld, email: String, initials: String, password: String) {
    add_to_batch(
        world,
        json!({"email": email, "initials": initials, "password": password}),
    );
}

#[given(expr = "with {int} generated users in the batch")]
fn with_generated_users_in_batch(world: &mut AppWorld, count: usize) {
    for index in 0..count {
        add_to_batch(
            world,
            json!({
                "email": format!("{index}generated@batch.example.com"),
                "initials": "name surname",
                "password": "passWORD1",
            }),
        );
    }
}

#[then("the response should contain a list of users")]
fn response_contains_a_list_of_users(world: &mut AppWorld) {
    assert!(
        world.reply().json().is_array(),
        "body: {}",
        world.reply().body
    );
}

#[given(expr = "with language {string}")]
fn with_language(world: &mut AppWorld, language: String) {
    world.draft.language = Some(language);
}

#[given(expr = "with graphql language {string}")]
fn with_graphql_language(world: &mut AppWorld, language: String) {
    world.draft.language = Some(language);
}

/// Registers `email` through the application, so that the address is taken for the next request.
async fn register(world: &mut AppWorld, email: &str, password: &str) {
    let body = json!({"email": email, "initials": DEFAULT_INITIALS, "password": password});
    world
        .send(
            "POST",
            "/api/users",
            Some("application/json"),
            &body.to_string(),
        )
        .await;
    assert_eq!(
        world.reply().status,
        201,
        "the user could not be created: {}",
        world.reply().body
    );
}

#[given(expr = "user with email {string} exists")]
async fn user_with_email_exists(world: &mut AppWorld, email: String) {
    register(world, &email, DEFAULT_PASSWORD).await;
}

/// The string literal of GraphQL for `text`.
pub(crate) fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

#[given(expr = "creating user with email {string} initials {string} password {string}")]
fn creating_user_with_graphql(
    world: &mut AppWorld,
    email: String,
    initials: String,
    password: String,
) {
    world.draft.mutation = Some(format!(
        "createUser(input: {{email: {}, initials: {}, password: {}}})",
        literal(&email),
        literal(&initials),
        literal(&password)
    ));
    world.draft.expected = vec![
        ("email".to_owned(), email),
        ("initials".to_owned(), initials),
    ];
}

#[given("requesting to return user's id and email")]
fn requesting_id_and_email(world: &mut AppWorld) {
    world.draft.selection = vec!["id".to_owned(), "email".to_owned()];
}

#[given("requesting to return user's id")]
fn requesting_id(world: &mut AppWorld) {
    world.draft.selection = vec!["id".to_owned()];
}

#[given("graphQL request is send")]
#[when("graphQL request is send")]
#[when("graphQL request is sent")]
async fn graphql_request_is_sent(world: &mut AppWorld) {
    let selection = if world.draft.selection.is_empty() {
        "id".to_owned()
    } else {
        world.draft.selection.join(" ")
    };
    let query = match (&world.draft.query, &world.draft.mutation) {
        (Some(field), _) if field.starts_with("users(") => {
            format!("query {{ {field} {{ edges {{ node {{ {selection} }} }} }} }}")
        }
        (Some(field), _) => format!("query {{ {field} {{ {selection} }} }}"),
        (None, Some(mutation)) => {
            format!("mutation {{ {mutation} {{ user {{ {selection} }} }} }}")
        }
        (None, None) => panic!("a query or a mutation was put together by a Given step"),
    };
    let body = json!({"query": query}).to_string();
    world
        .send("POST", "/api/graphql", Some("application/json"), &body)
        .await;
}

#[then(expr = "user with email {string} and initials {string} should be returned")]
fn user_should_be_returned(world: &mut AppWorld, email: String, initials: String) {
    let json = world.reply().json();
    let text = |member: &str| json.get(member).and_then(Value::as_str).map(str::to_owned);
    assert!(json.get("id").is_some(), "body: {}", world.reply().body);
    assert_eq!(text("email"), Some(email));
    assert_eq!(text("initials"), Some(initials));
    assert!(json.get("confirmed").is_some());
    assert!(json.get("password").is_none());
}

#[then(expr = "graphql error message should be {string}")]
fn graphql_error_message_should_be(world: &mut AppWorld, message: String) {
    let json = world.reply().json();
    assert_eq!(
        json.pointer("/errors/0/message").and_then(Value::as_str),
        Some(message.as_str()),
        "body: {}",
        world.reply().body
    );
}

/// The body of an update: the members that are not empty, as the PHP body serializer drops the
/// empty ones.
fn update_body(members: &[(&str, &str)]) -> String {
    let body: serde_json::Map<String, Value> = members
        .iter()
        .filter(|(_name, value)| !value.is_empty())
        .map(|(name, value)| ((*name).to_owned(), Value::String((*value).to_owned())))
        .collect();
    Value::Object(body).to_string()
}

#[given(
    expr = "updating user with email {string}, initials {string}, oldPassword {string}, newPassword {string}"
)]
fn updating_user(
    world: &mut AppWorld,
    email: String,
    initials: String,
    old_password: String,
    new_password: String,
) {
    world.draft.body = Some(update_body(&[
        ("email", &email),
        ("initials", &initials),
        ("oldPassword", &old_password),
        ("newPassword", &new_password),
    ]));
}

#[given(expr = "updating user with oldPassword {string}")]
fn updating_user_with_no_optional_fields(world: &mut AppWorld, old_password: String) {
    world.draft.body = Some(update_body(&[("oldPassword", &old_password)]));
}

#[given(expr = "updating user with id {string} and password {string} to new email {string}")]
fn graphql_updating_user_email(
    world: &mut AppWorld,
    id: String,
    old_password: String,
    email: String,
) {
    world.draft.mutation = Some(format!(
        "updateUser(input: {{id: {}, email: {}, password: {}}})",
        literal(&format!("/api/users/{id}")),
        literal(&email),
        literal(&old_password)
    ));
}

#[then(expr = "the account {string} should have accepted the privacy version {string}")]
async fn accepted_privacy_version(world: &mut AppWorld, email: String, version: String) {
    let stored: (Option<String>, bool) = sqlx::query_as(
        "SELECT privacy_version, privacy_accepted_at IS NOT NULL FROM users WHERE normalized_email = $1",
    )
    .bind(user_domain::user::normalize_email(&email))
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the account exists");
    assert_eq!(stored, (Some(version), true));
}

#[then(expr = "the account {string} should have no accepted privacy version")]
async fn no_accepted_privacy_version(world: &mut AppWorld, email: String) {
    let stored: (Option<String>, bool) = sqlx::query_as(
        "SELECT privacy_version, privacy_accepted_at IS NOT NULL FROM users WHERE normalized_email = $1",
    )
    .bind(user_domain::user::normalize_email(&email))
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the account exists");
    assert_eq!(stored, (None, false));
}

#[then(expr = "no account {string} should exist")]
async fn no_account(world: &mut AppWorld, email: String) {
    let accounts: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE normalized_email = $1")
            .bind(user_domain::user::normalize_email(&email))
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the accounts are counted");
    assert_eq!(accounts, 0);
}
