//! Steps that present a token the service must refuse, in the wording of `jwt_validation.feature`.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cucumber::given;
use jsonwebtoken::Algorithm;
use jsonwebtoken::{EncodingKey, Header};
use serde_json::{Value, json};
use test_support::keys::JWT_PRIVATE_PEM;

use crate::world::AppWorld;

/// A token over `claims` signed RS256 with the key of the tests.
pub(crate) fn sign(claims: &Value) -> String {
    let key = EncodingKey::from_rsa_pem(JWT_PRIVATE_PEM).expect("an RSA private key");
    jsonwebtoken::encode(&Header::new(Algorithm::RS256), claims, &key).expect("a signed token")
}

/// A token over `claims` signed with the shared secret `secret` under `algorithm`.
fn sign_hmac(algorithm: Algorithm, secret: &[u8], claims: &Value) -> String {
    let key = EncodingKey::from_secret(secret).expect("a shared secret");
    jsonwebtoken::encode(&Header::new(algorithm), claims, &key).expect("a signed token")
}

/// The claims of an access token that the service accepts at `now` (seconds since the epoch):
/// the user `subject` on the session `session_id`, valid for 15 minutes.
pub(crate) fn claims(subject: &str, session_id: &str, roles: &[&str], now: u64) -> Value {
    json!({
        "sub": subject,
        "iss": "vilnacrm-user-service",
        "aud": "vilnacrm-api",
        "exp": now.saturating_add(900),
        "iat": now,
        "nbf": now,
        "jti": "test-token",
        "sid": session_id,
        "roles": roles,
    })
}

const SUBJECT: &str = "0194a2b4-6c1e-7d3a-9f21-5b8c4d2e1a07";
const SESSION: &str = "e2e-session";

/// The claims of a valid token at the time of the scenario.
fn valid(world: &AppWorld) -> Value {
    claims(SUBJECT, SESSION, &["ROLE_USER"], world.now())
}

/// `claims` with `name` set to `value`.
fn with(mut claims: Value, name: &str, value: Value) -> Value {
    claims[name] = value;
    claims
}

fn present(world: &mut AppWorld, token: &str) {
    world.present_authorization(format!("Bearer {token}"));
}

#[given(expr = "I have a JWT with issuer {string}")]
fn wrong_issuer(world: &mut AppWorld, issuer: String) {
    let claims = with(valid(world), "iss", json!(issuer));
    present(world, &sign(&claims));
}

#[given(expr = "I have a JWT with audience {string}")]
fn wrong_audience(world: &mut AppWorld, audience: String) {
    let claims = with(valid(world), "aud", json!(audience));
    present(world, &sign(&claims));
}

#[given(expr = "I have a JWT signed with algorithm {string}")]
fn other_algorithm(world: &mut AppWorld, algorithm: String) {
    let claims = valid(world);
    let token = match algorithm.as_str() {
        "HS256" => sign_hmac(Algorithm::HS256, b"a-shared-secret", &claims),
        _ => unsigned(&claims),
    };
    present(world, &token);
}

/// A token with the `none` algorithm and no signature.
fn unsigned(claims: &Value) -> String {
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    format!(
        "{}.{}.",
        part(&json!({"typ": "JWT", "alg": "none"})),
        part(claims)
    )
}

#[given("I have an expired JWT")]
fn expired(world: &mut AppWorld) {
    let claims = with(valid(world), "exp", json!(world.now().saturating_sub(60)));
    present(world, &sign(&claims));
}

#[given("I have a JWT with nbf set to 1 hour in the future")]
fn not_yet_valid(world: &mut AppWorld) {
    let claims = with(valid(world), "nbf", json!(world.now().saturating_add(3600)));
    present(world, &sign(&claims));
}

#[given("I have a JWT with exp set to the current time")]
fn expires_now(world: &mut AppWorld) {
    let claims = with(valid(world), "exp", json!(world.now()));
    present(world, &sign(&claims));
}

#[given("I have a JWT with nbf set to the current time")]
fn valid_from_now(world: &mut AppWorld) {
    let claims = with(valid(world), "nbf", json!(world.now()));
    present(world, &sign(&claims));
}

#[given(expr = "I have a JWT without the {string} claim")]
fn without_claim(world: &mut AppWorld, claim: String) {
    let mut claims = valid(world);
    if let Some(object) = claims.as_object_mut() {
        object.remove(&claim);
    }
    present(world, &sign(&claims));
}

#[given("I have a JWT with tampered payload")]
fn tampered(world: &mut AppWorld) {
    let token = sign(&valid(world));
    let mut parts = token.split('.').map(str::to_owned);
    let (header, signature) = (parts.next().unwrap(), parts.nth(1).unwrap());
    let forged = with(valid(world), "sub", json!("someone-else"));
    let payload = URL_SAFE_NO_PAD.encode(forged.to_string());
    present(world, &format!("{header}.{payload}.{signature}"));
}

#[given(expr = "I have a malformed JWT {string}")]
fn malformed(world: &mut AppWorld, token: String) {
    present(world, &token);
}

#[given("I have an empty Authorization header")]
fn empty_authorization(world: &mut AppWorld) {
    world.present_authorization(String::new());
}

#[given("I have a Bearer token with extra leading space")]
fn extra_space(world: &mut AppWorld) {
    let token = sign(&valid(world));
    world.present_authorization(format!("Bearer  {token}"));
}

#[given(expr = "I have a JWT with valid claims and an extra claim {string} = {string}")]
fn extra_claim(world: &mut AppWorld, name: String, value: String) {
    let claims = with(valid(world), &name, json!(value));
    present(world, &sign(&claims));
}
