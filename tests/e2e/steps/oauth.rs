//! Steps of the token endpoint, in the wording of `oauth.feature`: a client is registered, its
//! credentials and the grant are passed, and the answer is one of the RFC 6749 documents of the
//! PHP service.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cucumber::{given, then, when};
use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::repository::ClientRepository as _;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use serde_json::{Map, Value, json};
use sqlx::PgPool;

use crate::world::AppWorld;

/// What the steps of a scenario have said about the token request so far.
#[derive(Debug, Default)]
pub(crate) struct OAuthScenario {
    credentials: Option<(String, String)>,
    parameters: Map<String, Value>,
}

/// Registers a client with the redirect URI `uri`; a client without a secret is public.
async fn register(world: &mut AppWorld, id: &str, secret: Option<&str>, uri: &str) {
    let url = world.database_url().await;
    let pool = PgPool::connect(&url)
        .await
        .expect("the scenario database is reachable");
    let hash = secret.map(|secret| Sha256ClientSecrets::new().hash(secret));
    let client = Client::new(
        ClientId::parse(id).expect("a client id"),
        format!("Client {id}"),
        hash,
    )
    .with_redirect_uris(vec![RedirectUri::parse(uri).expect("a redirect URI")]);
    PgClientRepository::new(pool.clone())
        .save(&client)
        .await
        .expect("the client is stored");
    pool.close().await;
}

fn pass(world: &mut AppWorld, id: &str, secret: &str, parameters: Value) {
    let scenario = &mut world.oauth;
    scenario.credentials = Some((id.to_owned(), secret.to_owned()));
    scenario.parameters = parameters.as_object().cloned().unwrap_or_default();
}

async fn send_token_request(world: &mut AppWorld, mut body: Map<String, Value>) {
    if let Some((id, secret)) = world.oauth.credentials.clone() {
        let encoded = STANDARD.encode(format!("{id}:{secret}"));
        world.present_authorization(format!("Basic {encoded}"));
    }
    body.extend(world.oauth.parameters.clone());
    world
        .send(
            "POST",
            "/api/oauth/token",
            Some("application/json"),
            &Value::Object(body).to_string(),
        )
        .await;
}

#[given(expr = "client with id {string}, secret {string} and redirect uri {string} exists")]
async fn client_exists(world: &mut AppWorld, id: String, secret: String, uri: String) {
    register(world, &id, Some(&secret), &uri).await;
}

#[given(expr = "public client with id {string} and redirect uri {string} exists")]
async fn public_client_exists(world: &mut AppWorld, id: String, uri: String) {
    register(world, &id, None, &uri).await;
}

#[given(expr = "passing client id {string} and client secret {string}")]
fn passing_id_and_secret(world: &mut AppWorld, id: String, secret: String) {
    pass(world, &id, &secret, json!({}));
}

#[given(
    expr = "passing client id {string}, client secret {string}, email {string} and password {string}"
)]
fn passing_id_secret_email_and_password(
    world: &mut AppWorld,
    id: String,
    secret: String,
    email: String,
    password: String,
) {
    pass(
        world,
        &id,
        &secret,
        json!({ "username": email, "password": password }),
    );
}

#[when(expr = "obtaining access token with {string} grant-type")]
async fn obtaining_access_token(world: &mut AppWorld, grant_type: String) {
    let mut body = Map::new();
    body.insert("grant_type".to_owned(), Value::String(grant_type));
    send_token_request(world, body).await;
}

#[when(expr = "obtaining access token without grant type")]
async fn obtaining_access_token_without_grant_type(world: &mut AppWorld) {
    let mut body = Map::new();
    if let Some((id, secret)) = world.oauth.credentials.clone() {
        body.insert("client_id".to_owned(), Value::String(id));
        body.insert("client_secret".to_owned(), Value::String(secret));
    }
    send_token_request(world, body).await;
}

#[then(expr = "access token should be provided")]
fn access_token_should_be_provided(world: &mut AppWorld) {
    let reply = world.reply();
    let json = reply.json();
    assert_eq!(reply.status, 200, "body: {}", reply.body);
    assert_eq!(json["token_type"], "Bearer");
    let expires_in = json["expires_in"].as_u64().expect("expires_in is a number");
    assert!((1..=3600).contains(&expires_in), "expires_in: {expires_in}");
    assert!(json["access_token"].is_string(), "body: {}", reply.body);
}

/// The answer is the error `error` of status `status`, described by `description`.
fn assert_error(world: &AppWorld, status: u16, error: &str, description: &str) {
    let reply = world.reply();
    let json = reply.json();
    assert_eq!(reply.status, status, "body: {}", reply.body);
    assert_eq!(json["error"], error, "body: {}", reply.body);
    assert_eq!(
        json["error_description"], description,
        "body: {}",
        reply.body
    );
}

#[then(expr = "unsupported grant type error should be returned")]
fn unsupported_grant_type_error(world: &mut AppWorld) {
    assert_error(
        world,
        400,
        "unsupported_grant_type",
        "The authorization grant type is not supported by the authorization server.",
    );
}

#[then(expr = "invalid credentials error should be returned")]
fn invalid_credentials_error(world: &mut AppWorld) {
    assert_error(world, 401, "invalid_client", "Client authentication failed");
}
