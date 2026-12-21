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
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository as _;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use serde_json::{Map, Value, json};
use service::bootstrap::argon2_hasher;
use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use sqlx::PgPool;
use user_domain::credential::PasswordHasher as _;
use user_domain::user::normalize_email;

use crate::world::{AppWorld, base_config};

/// What the steps of a scenario have said about the token request so far.
#[derive(Debug, Default)]
pub(crate) struct OAuthScenario {
    credentials: Option<(String, String)>,
    parameters: Map<String, Value>,
    /// The query of the authorization request.
    query: Vec<(String, String)>,
    /// The access token of the signed-in user.
    bearer: Option<String>,
    /// The authorization code the endpoint handed out.
    code: Option<String>,
    /// The refresh token the token endpoint handed out.
    refresh_token: Option<String>,
}

/// The `code_verifier` of RFC 7636 appendix B and its `S256` challenge.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const WRONG_VERIFIER: &str = "wrongVerifierwrongVerifierwrongVerifierwrong";

/// Registers a client with the redirect URI `uri`; a client without a secret is public.
async fn register(world: &mut AppWorld, id: &str, secret: Option<&str>, uri: &str) {
    register_with(world, id, secret, uri, Grant::ALL.to_vec()).await;
}

/// Registers a client that may use `grants`; a client with none may use no grant.
async fn register_with(
    world: &mut AppWorld,
    id: &str,
    secret: Option<&str>,
    uri: &str,
    grants: Vec<Grant>,
) {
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
    .with_redirect_uris(vec![RedirectUri::parse(uri).expect("a redirect URI")])
    .with_grants(grants);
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

#[given(expr = "client with id {string}, secret {string} and no grants exists")]
async fn client_without_grants_exists(world: &mut AppWorld, id: String, secret: String) {
    register_with(world, &id, Some(&secret), "https://example.com", Vec::new()).await;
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

// The authorization endpoint.

fn set_query(world: &mut AppWorld, name: &str, value: &str) {
    let query = &mut world.oauth.query;
    query.retain(|(existing, _)| existing != name);
    query.push((name.to_owned(), value.to_owned()));
}

#[given(expr = "passing client id {string} and redirect_uri {string}")]
fn passing_id_and_redirect_uri(world: &mut AppWorld, id: String, uri: String) {
    set_query(world, "client_id", &id);
    set_query(world, "redirect_uri", &uri);
}

#[given(expr = "using response type {string}")]
fn using_response_type(world: &mut AppWorld, response_type: String) {
    set_query(world, "response_type", &response_type);
}

#[given(expr = "requesting scope {string}")]
fn requesting_scope(world: &mut AppWorld, scope: String) {
    set_query(world, "scope", &scope);
}

#[given(expr = "using code challenge {string}")]
fn using_code_challenge(world: &mut AppWorld, challenge: String) {
    set_query(world, "code_challenge", &challenge);
}

#[given(expr = "using code challenge {string} and method {string}")]
fn using_code_challenge_and_method(world: &mut AppWorld, challenge: String, method: String) {
    set_query(world, "code_challenge", &challenge);
    set_query(world, "code_challenge_method", &method);
}

#[given(expr = "using PKCE with S256 method")]
fn using_pkce(world: &mut AppWorld) {
    set_query(world, "code_challenge", CHALLENGE);
    set_query(world, "code_challenge_method", "S256");
}

#[given(expr = "authenticating user with email {string} and password {string}")]
async fn authenticating_user(world: &mut AppWorld, email: String, password: String) {
    let hash = argon2_hasher(&base_config())
        .hash(&password)
        .await
        .expect("a hash");
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', $4, true, true)",
    )
    .bind(UuidV7Generator.generate().to_string())
    .bind(&email)
    .bind(normalize_email(&email))
    .bind(hash)
    .execute(&mut world.connect().await)
    .await
    .expect("the user is stored");
    world.forget_authorization();
    let body = json!({ "email": email, "password": password }).to_string();
    world
        .send("POST", "/api/signin", Some("application/json"), &body)
        .await;
    let token = world.reply().json()["access_token"]
        .as_str()
        .unwrap_or_else(|| panic!("the user signs in: {}", world.reply().body))
        .to_owned();
    world.oauth.bearer = Some(token);
}

async fn request_authorization(world: &mut AppWorld) {
    if let Some(token) = world.oauth.bearer.clone() {
        world.present_authorization(format!("Bearer {token}"));
    }
    let mut query = world.oauth.query.clone();
    if !query.iter().any(|(name, _)| name == "response_type") {
        query.push(("response_type".to_owned(), "code".to_owned()));
    }
    let query = query
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    world
        .send("GET", &format!("/api/oauth/authorize?{query}"), None, "")
        .await;
    world.forget_authorization();
}

#[when(expr = "I request the authorization endpoint")]
async fn requesting_authorization(world: &mut AppWorld) {
    request_authorization(world).await;
}

#[when(expr = "I request the authorization endpoint without approval")]
async fn requesting_authorization_without_approval(world: &mut AppWorld) {
    world.deny_consent();
    request_authorization(world).await;
}

async fn obtain_code(world: &mut AppWorld) {
    request_authorization(world).await;
    let reply = world.reply();
    assert_eq!(reply.status, 302, "body: {}", reply.body);
    let code = redirect_parameters(world)
        .into_iter()
        .find(|(name, _)| name == "code")
        .map(|(_, value)| value)
        .expect("the redirect carries a code");
    world.oauth.code = Some(code);
}

#[given(expr = "obtaining auth code")]
async fn obtaining_auth_code(world: &mut AppWorld) {
    obtain_code(world).await;
}

#[given(expr = "obtaining auth code with PKCE")]
async fn obtaining_auth_code_with_pkce(world: &mut AppWorld) {
    using_pkce(world);
    obtain_code(world).await;
}

/// What the token request of the `authorization_code` grant carries.
struct Redemption<'a> {
    /// The client id and secret of a confidential client; a public client has none.
    credentials: Option<(&'a str, &'a str)>,
    id: &'a str,
    uri: &'a str,
    /// The code to pass; the one the endpoint handed out when absent.
    code: Option<String>,
    verifier: Option<&'a str>,
}

fn pass_code(world: &mut AppWorld, redemption: Redemption<'_>) {
    let mut parameters = Map::new();
    parameters.insert("redirect_uri".to_owned(), json!(redemption.uri));
    if let Some(code) = redemption.code.or_else(|| world.oauth.code.clone()) {
        parameters.insert("code".to_owned(), json!(code));
    }
    if let Some(verifier) = redemption.verifier {
        parameters.insert("code_verifier".to_owned(), json!(verifier));
    }
    if redemption.credentials.is_none() {
        parameters.insert("client_id".to_owned(), json!(redemption.id));
    }
    let scenario = &mut world.oauth;
    scenario.credentials = redemption
        .credentials
        .map(|(id, secret)| (id.to_owned(), secret.to_owned()));
    scenario.parameters = parameters;
}

#[given(
    expr = "passing client id {string}, client secret {string}, redirect_uri {string} and auth code"
)]
fn passing_confidential_code(world: &mut AppWorld, id: String, secret: String, uri: String) {
    pass_code(
        world,
        Redemption {
            credentials: Some((&id, &secret)),
            id: &id,
            uri: &uri,
            code: None,
            verifier: None,
        },
    );
}

#[given(
    expr = "passing client id {string}, client secret {string}, redirect_uri {string} and auth code {string}"
)]
fn passing_confidential_given_code(
    world: &mut AppWorld,
    id: String,
    secret: String,
    uri: String,
    code: String,
) {
    pass_code(
        world,
        Redemption {
            credentials: Some((&id, &secret)),
            id: &id,
            uri: &uri,
            code: Some(code),
            verifier: None,
        },
    );
}

#[given(expr = "passing client id {string}, redirect_uri {string}, auth code and code verifier")]
fn passing_public_code(world: &mut AppWorld, id: String, uri: String) {
    pass_code(
        world,
        Redemption {
            credentials: None,
            id: &id,
            uri: &uri,
            code: None,
            verifier: Some(VERIFIER),
        },
    );
}

#[given(
    expr = "passing client id {string}, redirect_uri {string}, auth code and wrong code verifier"
)]
fn passing_public_code_with_wrong_verifier(world: &mut AppWorld, id: String, uri: String) {
    pass_code(
        world,
        Redemption {
            credentials: None,
            id: &id,
            uri: &uri,
            code: None,
            verifier: Some(WRONG_VERIFIER),
        },
    );
}

// The refresh-token grant.

#[then(expr = "refresh token should be provided")]
fn refresh_token_should_be_provided(world: &mut AppWorld) {
    let reply = world.reply();
    assert_eq!(reply.status, 200, "body: {}", reply.body);
    let token = reply.json()["refresh_token"]
        .as_str()
        .unwrap_or_else(|| panic!("a refresh token is provided: {}", reply.body))
        .to_owned();
    world.oauth.refresh_token = Some(token);
}

fn pass_refresh_token(world: &mut AppWorld, id: &str, secret: &str, token: String) {
    pass(world, id, secret, json!({ "refresh_token": token }));
}

#[then(expr = "passing client id {string}, client secret {string} and refresh token")]
#[given(expr = "passing client id {string}, client secret {string} and refresh token")]
fn passing_refresh_token(world: &mut AppWorld, id: String, secret: String) {
    let token = world
        .oauth
        .refresh_token
        .clone()
        .expect("a refresh token was provided before");
    pass_refresh_token(world, &id, &secret, token);
}

#[given(expr = "passing client id {string}, client secret {string} and refresh token {string}")]
fn passing_given_refresh_token(world: &mut AppWorld, id: String, secret: String, token: String) {
    pass_refresh_token(world, &id, &secret, token);
}

#[then(expr = "invalid refresh token error should be returned")]
fn invalid_refresh_token_error(world: &mut AppWorld) {
    assert_error(world, 400, "invalid_grant", "The refresh token is invalid.");
}

// The answers.

/// The text of `value` as a query component: everything but the unreserved characters is escaped.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn decode(value: &str) -> String {
    let bytes = value.replace('+', " ").into_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut rest = bytes.as_slice();
    while let Some((&byte, tail)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        if let Some(value) = escaped {
            decoded.push(value);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            decoded.push(byte);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// The parameters of the `Location` of the last reply: the query, or the fragment.
fn redirect_parameters(world: &AppWorld) -> Vec<(String, String)> {
    let location = world
        .reply()
        .header_values("location")
        .first()
        .copied()
        .expect("the reply redirects")
        .to_owned();
    let (_, parameters) = location
        .split_once(['?', '#'])
        .expect("the location has parameters");
    parameters
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name), decode(value))
        })
        .collect()
}

#[then(expr = "authorization redirect error {string} with description {string} should be returned")]
fn authorization_redirect_error(world: &mut AppWorld, error: String, description: String) {
    let reply = world.reply();
    assert_eq!(reply.status, 302, "body: {}", reply.body);
    let parameters = redirect_parameters(world);
    let value = |name: &str| {
        parameters
            .iter()
            .find(|(existing, _)| existing == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(value("error"), Some(error.as_str()), "{parameters:?}");
    assert_eq!(
        value("error_description"),
        Some(description.as_str()),
        "{parameters:?}"
    );
}

#[then(expr = "unauthorized error should be returned")]
fn unauthorized_error(world: &mut AppWorld) {
    let reply = world.reply();
    let json = reply.json();
    assert_eq!(reply.status, 401, "body: {}", reply.body);
    assert_eq!(json["title"], "Unauthorized", "body: {}", reply.body);
    assert_eq!(
        json["detail"], "Authentication required.",
        "body: {}",
        reply.body
    );
}

#[then(expr = "unsupported response type error should be returned")]
fn unsupported_response_type_error(world: &mut AppWorld) {
    unsupported_grant_type_error(world);
}

#[then(expr = "invalid request error should be returned")]
fn invalid_request_error(world: &mut AppWorld) {
    assert_error(
        world,
        400,
        "invalid_request",
        "The request is missing a required parameter, includes an invalid parameter value, \
         includes a parameter more than once, or is otherwise malformed.",
    );
}

#[then(expr = "invalid grant error should be returned")]
fn invalid_grant_error(world: &mut AppWorld) {
    assert_error(
        world,
        400,
        "invalid_grant",
        "The provided authorization grant (e.g., authorization code, resource owner \
         credentials) or refresh token is invalid, expired, revoked, does not match the \
         redirection URI used in the authorization request, or was issued to another client.",
    );
}
