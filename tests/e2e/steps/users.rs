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

#[given("sending empty body")]
fn sending_empty_body(world: &mut AppWorld) {
    world.draft.body = Some("{}".to_owned());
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

#[given(expr = "user with email {string} and password {string} exists")]
async fn user_with_email_and_password_exists(
    world: &mut AppWorld,
    email: String,
    password: String,
) {
    register(world, &email, &password).await;
}

/// The string literal of GraphQL for `text`.
fn literal(text: &str) -> String {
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
}

#[given("requesting to return user's id and email")]
fn requesting_id_and_email(world: &mut AppWorld) {
    world.draft.selection = vec!["id".to_owned(), "email".to_owned()];
}

#[given("requesting to return user's id")]
fn requesting_id(world: &mut AppWorld) {
    world.draft.selection = vec!["id".to_owned()];
}

#[when("graphQL request is send")]
#[when("graphQL request is sent")]
async fn graphql_request_is_sent(world: &mut AppWorld) {
    let mutation = world
        .draft
        .mutation
        .clone()
        .expect("a mutation was put together by a Given step");
    let selection = world.draft.selection.join(" ");
    let query = format!("mutation {{ {mutation} {{ user {{ {selection} }} }} }}");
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
