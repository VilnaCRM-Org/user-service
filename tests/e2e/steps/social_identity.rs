//! Steps of `social_identity_linking.feature`: starting a link, the result of the callback, the
//! linked providers in the database and in the outbox, and the GraphQL list and unlink.
//!
//! The providers are the deterministic ones of `social.rs`; the events are read from the outbox
//! table, where the link and the unlink append them.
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
use user_domain::user::normalize_email;

use super::social::account_id;
use crate::world::AppWorld;

/// The id of the account of `email`.
async fn user_id(world: &mut AppWorld, email: &str) -> String {
    sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
        .bind(normalize_email(email))
        .fetch_one(&mut world.connect().await)
        .await
        .unwrap_or_else(|_| panic!("user {email} not found"))
}

/// How many links of `provider` the account `provider_id` has, and for which user.
async fn owner_of(world: &mut AppWorld, provider: &str, provider_id: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT user_id FROM social_identities WHERE provider = $1 AND provider_id = $2",
    )
    .bind(provider)
    .bind(provider_id)
    .fetch_optional(&mut world.connect().await)
    .await
    .expect("the links are readable")
}

async fn links_of(world: &mut AppWorld, email: &str, provider: Option<&str>) -> i64 {
    let id = user_id(world, email).await;
    sqlx::query_scalar(
        "SELECT count(*) FROM social_identities WHERE user_id = $1 AND ($2::text IS NULL OR provider = $2)",
    )
    .bind(id)
    .bind(provider)
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the links are countable")
}

async fn events_of(world: &mut AppWorld, kind: &str, user: Option<(&str, &str)>) -> i64 {
    let (id, provider) = match user {
        Some((id, provider)) => (Some(id.to_owned()), Some(provider.to_owned())),
        None => (None, None),
    };
    sqlx::query_scalar(
        "SELECT count(*) FROM outbox_messages WHERE event_type = $1 \
         AND ($2::text IS NULL OR payload::jsonb -> 'data' ->> 'userId' = $2) \
         AND ($3::text IS NULL OR payload::jsonb -> 'data' ->> 'provider' = $3)",
    )
    .bind(format!("oauth.social_identity_{kind}"))
    .bind(id)
    .bind(provider)
    .fetch_one(&mut world.connect().await)
    .await
    .expect("the outbox is countable")
}

async fn graphql(world: &mut AppWorld, query: &str) {
    let body = json!({"query": query}).to_string();
    world
        .send("POST", "/api/graphql", Some("application/json"), &body)
        .await;
}

#[then(expr = "I store the OAuth state from the authorization URL as {string}")]
fn store_state_from_authorization_url(world: &mut AppWorld, name: String) {
    let url = world.reply().json()["authorization_url"]
        .as_str()
        .expect("the response has an authorization url")
        .to_owned();
    let state = url
        .split_once('?')
        .map(|(_, query)| query)
        .and_then(|query| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix("state="))
        })
        .expect("the url carries a state")
        .to_owned();
    world.social.states.insert(name, state);
}

#[then(expr = "I store the literal {string} as {string}")]
fn store_literal(world: &mut AppWorld, literal: String, name: String) {
    world.social.cookies.insert(name, literal);
}

fn assert_redirect(world: &AppWorld, result: &str, provider: &str) {
    let reply = world.reply();
    assert_eq!(reply.status, 302, "body: {}", reply.body);
    let location = reply
        .header_values("location")
        .first()
        .copied()
        .unwrap_or_default();
    assert!(
        location.contains(&format!("social_link={result}&provider={provider}")),
        "location: {location}"
    );
}

#[then(expr = "the response should redirect to the frontend with social link result {string}")]
fn redirects_with_result(world: &mut AppWorld, result: String) {
    assert_redirect(world, &result, "github");
}

#[then(
    expr = "the response should redirect to the frontend with social link result {string} for provider {string}"
)]
fn redirects_with_result_for_provider(world: &mut AppWorld, result: String, provider: String) {
    assert_redirect(world, &result, &provider);
}

#[then("the response should not carry any token or session cookie")]
fn carries_no_token(world: &mut AppWorld) {
    let reply = world.reply();
    assert_eq!(reply.header_values("set-cookie").len(), 0);
    assert!(!reply.body.contains("access_token"));
    assert!(!reply.body.contains("refresh_token"));
}

#[then("the response should indicate sudo mode is required")]
fn sudo_mode_is_required(world: &mut AppWorld) {
    let reply = world.reply();
    assert_eq!(reply.status, 403);
    assert!(
        reply.body.contains("Re-authentication required"),
        "body: {}",
        reply.body
    );
}

#[given("I have an invalid Bearer token")]
fn invalid_bearer(world: &mut AppWorld) {
    world.present_authorization("Bearer not.a.token".to_owned());
}

#[given(expr = "the {string} account {string} is linked to user {string}")]
#[then(expr = "the {string} account {string} is linked to user {string}")]
async fn account_is_linked(world: &mut AppWorld, provider: String, code: String, email: String) {
    let id = user_id(world, &email).await;
    let provider_id = account_id(&provider, &code);
    sqlx::query(
        "INSERT INTO social_identities (id, provider, provider_id, user_id, created_at, last_used_at) \
         VALUES ($1, $2, $3, $4, now(), now())",
    )
    .bind(format!("linked-{provider}-{code}"))
    .bind(&provider)
    .bind(provider_id)
    .bind(id)
    .execute(&mut world.connect().await)
    .await
    .expect("the link is stored");
}

#[given(expr = "user {string} has no known password")]
async fn has_no_known_password(world: &mut AppWorld, email: String) {
    sqlx::query("UPDATE users SET has_password = false WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .execute(&mut world.connect().await)
        .await
        .expect("the flag is stored");
}

#[then(expr = "user {string} should have a linked {string} identity")]
async fn has_linked_identity(world: &mut AppWorld, email: String, provider: String) {
    assert_eq!(links_of(world, &email, Some(&provider)).await, 1);
}

#[then(expr = "user {string} should not have a linked {string} identity")]
async fn has_no_linked_identity(world: &mut AppWorld, email: String, provider: String) {
    assert_eq!(links_of(world, &email, Some(&provider)).await, 0);
}

#[then(expr = "user {string} should have {int} linked social identities")]
async fn has_linked_identities(world: &mut AppWorld, email: String, count: i64) {
    assert_eq!(links_of(world, &email, None).await, count);
}

#[then(expr = "the {string} account {string} should belong to user {string}")]
async fn account_belongs_to(world: &mut AppWorld, provider: String, code: String, email: String) {
    let expected = user_id(world, &email).await;
    let owner = owner_of(world, &provider, &account_id(&provider, &code)).await;
    assert_eq!(owner, Some(expected));
}

#[then(expr = "no user should exist with email {string}")]
async fn no_user_with_email(world: &mut AppWorld, email: String) {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE normalized_email = $1")
        .bind(normalize_email(&email))
        .fetch_one(&mut world.connect().await)
        .await
        .expect("the users are countable");
    assert_eq!(count, 0);
}

#[then(expr = "user {string} should still be unconfirmed")]
async fn still_unconfirmed(world: &mut AppWorld, email: String) {
    let confirmed: bool =
        sqlx::query_scalar("SELECT confirmed FROM users WHERE normalized_email = $1")
            .bind(normalize_email(&email))
            .fetch_one(&mut world.connect().await)
            .await
            .expect("the user is stored");
    assert!(!confirmed);
}

#[then(
    expr = "a social identity {word} event should have been published for user {string} and provider {string}"
)]
async fn event_was_published(world: &mut AppWorld, kind: String, email: String, provider: String) {
    let id = user_id(world, &email).await;
    assert_eq!(events_of(world, &kind, Some((&id, &provider))).await, 1);
}

#[then(expr = "no social identity {word} event should have been published")]
async fn no_event_was_published(world: &mut AppWorld, kind: String) {
    assert_eq!(events_of(world, &kind, None).await, 0);
}

#[when("I query my linked social identities through GraphQL")]
async fn list_identities(world: &mut AppWorld) {
    graphql(
        world,
        "{ socialIdentities { edges { node { provider createdAt lastUsedAt } } } }",
    )
    .await;
}

#[when(expr = "I query the social identity with id {string} through GraphQL")]
async fn read_identity(world: &mut AppWorld, id: String) {
    let query = format!(
        "{{ socialIdentity(id: {}) {{ provider createdAt lastUsedAt }} }}",
        Value::String(id)
    );
    graphql(world, &query).await;
}

#[when(expr = "I unlink the {string} social identity through GraphQL")]
async fn unlink_identity(world: &mut AppWorld, provider: String) {
    let query = format!(
        "mutation {{ unlinkSocialIdentityUser(input: {{provider: {}}}) {{ clientMutationId }} }}",
        Value::String(provider)
    );
    graphql(world, &query).await;
}

fn listed(world: &AppWorld) -> Vec<Value> {
    world
        .reply()
        .json()
        .pointer("/data/socialIdentities/edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[then(expr = "the GraphQL social identities should be exactly {string}")]
fn identities_are(world: &mut AppWorld, expected: String) {
    let mut providers: Vec<String> = listed(world)
        .iter()
        .filter_map(|edge| edge.pointer("/node/provider").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    providers.sort();
    assert_eq!(
        providers.join(","),
        expected,
        "body: {}",
        world.reply().body
    );
}

#[then("every listed social identity should expose when it was linked and last used")]
fn identities_expose_moments(world: &mut AppWorld) {
    let edges = listed(world);
    assert_ne!(edges.len(), 0);
    for edge in edges {
        assert!(
            edge.pointer("/node/createdAt")
                .is_some_and(Value::is_string)
        );
        assert!(
            edge.pointer("/node/lastUsedAt")
                .is_some_and(Value::is_string)
        );
    }
}

#[then(expr = "the GraphQL response body should contain {string}")]
fn body_contains(world: &mut AppWorld, text: String) {
    assert!(world.reply().body.contains(&text));
}

#[then(expr = "the GraphQL response body should not contain {string}")]
fn body_does_not_contain(world: &mut AppWorld, text: String) {
    assert!(
        !world.reply().body.contains(&text),
        "body: {}",
        world.reply().body
    );
}

#[then("the GraphQL social identity should be null")]
fn identity_is_null(world: &mut AppWorld) {
    let json = world.reply().json();
    assert_eq!(json.pointer("/data/socialIdentity"), Some(&Value::Null));
}

#[then(expr = "the GraphQL social identity provider should be {string}")]
fn identity_provider_is(world: &mut AppWorld, provider: String) {
    let json = world.reply().json();
    assert_eq!(
        json.pointer("/data/socialIdentity/provider")
            .and_then(Value::as_str),
        Some(provider.as_str()),
        "body: {}",
        world.reply().body
    );
}

#[then(expr = "the graphql error status should be {string}")]
fn quoted_error_status_is(world: &mut AppWorld, status: String) {
    let json = world.reply().json();
    assert_eq!(
        json.pointer("/errors/0/extensions/status"),
        Some(&json!(status.parse::<u16>().expect("a status code"))),
        "body: {}",
        world.reply().body
    );
}
