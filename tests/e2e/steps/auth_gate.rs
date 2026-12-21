//! Steps of `auth_gate.feature` and `jwt_validation.feature`, in the wording of the PHP
//! `AuthenticatedUserContext`, `JwtTokenContext`, `JwtSessionContext`, `UserRequestContext` and
//! `TwoFactorManagementRequestContext`: the bodies of the requests that the gate scenarios send, the
//! bearer and cookie credentials, the tokens forged in a way the service must refuse and the tokens
//! of real sign-ins.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use std::net::IpAddr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cucumber::{given, then, when};
use serde_json::{Map, Value, json};

use crate::steps::auth::claims;
use crate::steps::avatar::{current_user_id, user_id};
use crate::steps::sign_in::{TIME_STEP_SECONDS, totp_code};
use crate::world::{AppWorld, Principal};

/// The name of the cookie of the access token.
const COOKIE: &str = "__Host-auth_token";
/// The password of the accounts the steps create or sign in.
const PASSWORD: &str = "passWORD1";
/// The subject and the session of the tokens the steps forge.
const SUBJECT: &str = "0194a2b4-6c1e-7d3a-9f21-5b8c4d2e1a07";
const SESSION: &str = "e2e-session";

/// Puts the members that are present into the JSON body of the next request.
fn body_of(members: &[(&str, Option<&str>)]) -> String {
    let object: Map<String, Value> = members
        .iter()
        .filter_map(|(name, value)| value.map(|value| ((*name).to_owned(), json!(value))))
        .collect();
    Value::Object(object).to_string()
}

#[given(expr = "updating user with email {string}, initials {string}, oldPassword {string}")]
fn updating_user(world: &mut AppWorld, email: String, initials: String, old: String) {
    world.set_request_body(body_of(&[
        ("email", Some(&email)),
        ("initials", Some(&initials)),
        ("oldPassword", Some(&old)),
    ]));
}

// Credentials.

#[given(expr = "I am authenticated via bearer token as user {string}")]
#[given(expr = "I have a valid Bearer token for user {string}")]
async fn bearer_token(world: &mut AppWorld, email: String) {
    world.authenticate(Principal {
        email: Some(email),
        id: None,
        role: None,
        scopes: None,
    });
    // As the PHP step does, the account of the address exists from now on.
    current_user_id(world).await;
}

/// Presents the access token of the account of `email` as the cookie of the request, on a session of
/// its own; the account is created when it does not exist.
async fn present_cookie(world: &mut AppWorld, email: &str, id: Option<String>) {
    let id = match id {
        Some(id) => id,
        None => user_id(world, email).await,
    };
    let principal = Principal {
        email: Some(email.to_owned()),
        id: Some(id.clone()),
        role: None,
        scopes: None,
    };
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at, remember_me) \
         VALUES ($1, $2, '127.0.0.1', 'e2e', now(), TIMESTAMPTZ '2100-01-01 00:00:00+00', false) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(principal.session_id())
    .bind(&id)
    .execute(&mut world.connect().await)
    .await
    .expect("the session is stored");
    let token = principal.token(world.now());
    world.set_request_cookie(&format!("{COOKIE}={token}"));
}

#[given(expr = "I am authenticated via session cookie as user {string}")]
#[given(expr = "I have a valid session cookie for user {string}")]
async fn session_cookie(world: &mut AppWorld, email: String) {
    present_cookie(world, &email, None).await;
}

#[given(expr = "I am authenticated via session cookie as user {string} with id {string}")]
async fn session_cookie_with_id(world: &mut AppWorld, email: String, id: String) {
    super::profile::insert_user_for(world, &email, &id, PASSWORD).await;
    present_cookie(world, &email, Some(id)).await;
}

#[then(expr = "the authenticated user should be {string}")]
async fn authenticated_user_is(world: &mut AppWorld, email: String) {
    // The account of the bearer token reads its own record; another account would be refused.
    let id = user_id(world, &email).await;
    world
        .send("GET", &format!("/api/users/{id}"), None, "")
        .await;
    assert_eq!(
        world.reply().status,
        200,
        "the request is not the one of {email}: {}",
        world.reply().body
    );
}

// Forged tokens.

/// A token with the header and the payload of a valid one, and a signature that is no signature.
fn unsigned_token(world: &AppWorld, name: &str, value: &Value) -> String {
    let mut payload = claims(SUBJECT, SESSION, &["ROLE_USER"], world.now());
    payload[name] = value.clone();
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    format!(
        "{}.{}.signature",
        part(&json!({"typ": "JWT", "alg": "RS256"})),
        part(&payload)
    )
}

#[given(regex = r"^I have a JWT with (issuer|audience) as array (\[.*\])$")]
fn claim_as_array(world: &mut AppWorld, claim: String, array: String) {
    let name = if claim == "issuer" { "iss" } else { "aud" };
    let value: Value = serde_json::from_str(&array).expect("a JSON array");
    let token = unsigned_token(world, name, &value);
    world.present_authorization(format!("Bearer {token}"));
}

#[given(expr = "I have a JWT with only header and payload {string}")]
#[given(expr = "I have a JWT with empty signature {string}")]
fn incomplete_token(world: &mut AppWorld, token: String) {
    world.present_authorization(format!("Bearer {token}"));
}

// Tokens of real sign-ins.

/// Signs `email` in (from the peer `ip`, with the `user_agent`) and presents the access token it got.
async fn sign_in_and_present(
    world: &mut AppWorld,
    email: &str,
    ip: Option<IpAddr>,
    user_agent: Option<&str>,
) -> String {
    if let Some(ip) = ip {
        world.set_peer(ip);
    }
    if let Some(user_agent) = user_agent {
        world.add_request_header("user-agent", user_agent);
    }
    world.set_request_body(json!({"email": email, "password": PASSWORD}).to_string());
    world.send("POST", "/api/signin", None, "").await;
    assert_eq!(
        world.reply().status,
        200,
        "the sign-in failed: {}",
        world.reply().body
    );
    let token = world
        .reply()
        .json()
        .get("access_token")
        .and_then(Value::as_str)
        .expect("the sign-in issued an access token")
        .to_owned();
    world.remove_request_header("user-agent");
    world.present_authorization(format!("Bearer {token}"));
    token
}

#[given(expr = "user {string} has signed in from IP {string}")]
async fn signed_in_from_ip(world: &mut AppWorld, email: String, ip: String) {
    let ip = ip.parse().expect("an IP address");
    sign_in_and_present(world, &email, Some(ip), None).await;
}

#[given(expr = "user {string} has signed in with User-Agent {string}")]
async fn signed_in_with_user_agent(world: &mut AppWorld, email: String, user_agent: String) {
    sign_in_and_present(world, &email, None, Some(&user_agent)).await;
}

#[given(expr = "user {string} has signed in and the session was subsequently revoked")]
async fn signed_in_and_revoked(world: &mut AppWorld, email: String) {
    sign_in_and_present(world, &email, None, None).await;
    sqlx::query(
        "UPDATE auth_sessions SET revoked_at = now() \
         WHERE user_id = (SELECT id::text FROM users WHERE normalized_email = $1)",
    )
    .bind(user_domain::user::normalize_email(&email))
    .execute(&mut world.connect().await)
    .await
    .expect("the session is revoked");
}

#[given(expr = "I use the access token from a different IP {string}")]
fn from_another_ip(world: &mut AppWorld, ip: String) {
    world.set_peer(ip.parse().expect("an IP address"));
}

#[given(expr = "I use the access token with User-Agent {string}")]
fn with_another_user_agent(world: &mut AppWorld, user_agent: String) {
    world.add_request_header("user-agent", &user_agent);
}

// GraphQL.

#[when(expr = "I execute GraphQL mutation resendEmailTo for user {string}")]
async fn resend_email_mutation(world: &mut AppWorld, id: String) {
    super::graphql_auth::send_user_mutation(
        world,
        "resendEmailToUser",
        &format!("id: {}", Value::String(format!("/api/users/{id}"))),
        "id email",
    )
    .await;
}

// The second factor, as far as the gate scenarios need it.

/// Where the secret of the 2FA setup of the scenario is remembered.
pub(crate) const SECRET: &str = "two_factor_secret";
/// The key of the time step that the confirming code of the scenario spent, as text.
pub(crate) const CONFIRMED_STEP: &str = "two_factor_confirmed_step";

#[given("I have completed 2FA setup")]
async fn completed_two_factor_setup(world: &mut AppWorld) {
    world.send("POST", "/api/2fa/setup", None, "").await;
    assert_eq!(
        world.reply().status,
        200,
        "the 2FA setup failed: {}",
        world.reply().body
    );
    let secret = world
        .reply()
        .json()
        .get("secret")
        .and_then(Value::as_str)
        .expect("the setup answered a secret")
        .to_owned();
    world.sign_in.texts.insert(SECRET.to_owned(), secret);
}

#[given("confirming 2FA with a valid TOTP code")]
fn confirming_with_valid_code(world: &mut AppWorld) {
    // The secret of the setup that answered last, or the one a setup step remembered.
    let secret = world
        .last_reply()
        .and_then(|reply| {
            reply
                .json()
                .get("secret")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| world.sign_in.texts.get(SECRET).cloned())
        .expect("the 2FA setup stored a secret");
    world
        .sign_in
        .texts
        .insert(SECRET.to_owned(), secret.clone());
    let code = totp_code(&secret, world.now());
    // The confirmation spends the step of its code (RFC 6238 section 5.2): later codes of the
    // scenario must be of a step after it.
    world.sign_in.texts.insert(
        CONFIRMED_STEP.to_owned(),
        (world.now() / TIME_STEP_SECONDS).to_string(),
    );
    world.set_request_body(body_of(&[("twoFactorCode", Some(&code))]));
}
