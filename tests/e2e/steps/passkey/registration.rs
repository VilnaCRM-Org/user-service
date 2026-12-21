//! Steps of the passkey registration of a signed-in user, with a software authenticator.
//!
//! The authenticator keeps a P-256 key, answers the creation options of the service with an
//! attestation of the format `none`, and signs nothing else: the registration needs no assertion.
//! The PHP suite has no feature for the registration; these steps are the building blocks of one.
use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crypto_glue::ecdsa_p256::{self, EcdsaP256PrivateKey, EcdsaP256PublicSec1Point};
use cucumber::{given, then, when};
use serde_cbor_2::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use sqlx::Row as _;

use crate::world::AppWorld;

/// The origin the browser of the steps runs on: the first of the default allowed origins.
const ORIGIN: &str = "http://localhost";
/// User present, user verified and attested credential data included.
const FLAGS: u8 = 0x01 | 0x04 | 0x40;

/// A software authenticator with a P-256 key.
#[derive(Debug)]
pub(crate) struct Authenticator {
    secret: EcdsaP256PrivateKey,
    credential_id: Vec<u8>,
}

fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

impl Authenticator {
    fn new() -> Self {
        let secret = ecdsa_p256::new_key();
        let point = EcdsaP256PublicSec1Point::from(&secret.public_key());
        let mut material = point.x().expect("an x coordinate").to_vec();
        material.extend(point.y().expect("a y coordinate"));
        Self {
            secret,
            credential_id: sha256(&material)[..16].to_vec(),
        }
    }

    /// The public key as a COSE key: ES256 over the curve P-256.
    fn cose_key(&self) -> Vec<u8> {
        let point = EcdsaP256PublicSec1Point::from(&self.secret.public_key());
        let entry = |key: i128, value: Cbor| (Cbor::Integer(key), value);
        let key = Cbor::Map(
            [
                entry(1, Cbor::Integer(2)),
                entry(3, Cbor::Integer(-7)),
                entry(-1, Cbor::Integer(1)),
                entry(
                    -2,
                    Cbor::Bytes(point.x().expect("an x coordinate").to_vec()),
                ),
                entry(-3, Cbor::Bytes(point.y().expect("a y coordinate").to_vec())),
            ]
            .into_iter()
            .collect(),
        );
        serde_cbor_2::to_vec(&key).expect("a COSE key")
    }

    /// The JSON of `navigator.credentials.create()` answering the creation `options`.
    fn create(&self, options: &Value) -> Value {
        let rp_id = options["rp"]["id"].as_str().expect("a relying party id");
        let challenge = options["challenge"].as_str().expect("a challenge");
        let mut data = sha256(rp_id.as_bytes());
        data.push(FLAGS);
        data.extend(0_u32.to_be_bytes());
        data.extend([0_u8; 16]);
        data.extend(
            u16::try_from(self.credential_id.len())
                .expect("a short credential id")
                .to_be_bytes(),
        );
        data.extend(&self.credential_id);
        data.extend(self.cose_key());
        let object = Cbor::Map(
            [
                (Cbor::Text("fmt".to_owned()), Cbor::Text("none".to_owned())),
                (Cbor::Text("attStmt".to_owned()), Cbor::Map(BTreeMap::new())),
                (Cbor::Text("authData".to_owned()), Cbor::Bytes(data)),
            ]
            .into_iter()
            .collect(),
        );
        let client_data =
            json!({"type": "webauthn.create", "challenge": challenge, "origin": ORIGIN, "crossOrigin": false})
                .to_string();
        json!({
            "id": encode(&self.credential_id),
            "rawId": encode(&self.credential_id),
            "type": "public-key",
            "response": {
                "attestationObject": encode(&serde_cbor_2::to_vec(&object).expect("an object")),
                "clientDataJSON": encode(client_data.as_bytes()),
                "transports": ["internal"],
            },
        })
    }
}

/// What the steps of a scenario know about the passkey users.
#[derive(Debug, Default)]
pub(crate) struct RegistrationScenario {
    /// The first authenticator of each user, by e-mail address.
    authenticators: BTreeMap<String, Authenticator>,
}

/// Posts `body` to `path` as JSON and answers the JSON of the reply.
async fn post(world: &mut AppWorld, path: &str, body: &Value) -> Value {
    world
        .send("POST", path, Some("application/json"), &body.to_string())
        .await;
    world.reply().json()
}

/// Signs `email` up with `authenticator`, and answers the access token.
async fn sign_up(world: &mut AppWorld, email: &str, authenticator: &Authenticator) -> String {
    let options = post(
        world,
        "/api/passkeys/signup/options",
        &json!({"email": email, "initials": "PK", "displayName": "Passkey Behat"}),
    )
    .await;
    let completed = post(
        world,
        "/api/passkeys/signup/complete",
        &json!({
            "challengeId": options["challenge_id"],
            "credential": authenticator.create(&options["public_key"]),
            "label": "Software authenticator",
        }),
    )
    .await;
    assert_eq!(world.reply().status, 200, "{completed}");
    completed["access_token"]
        .as_str()
        .expect("an access token")
        .to_owned()
}

/// Runs both steps of the registration with `authenticator`; the last reply is the second.
async fn register(world: &mut AppWorld, authenticator: &Authenticator, label: &str) {
    let options = post(world, "/api/passkeys/register/options", &json!({})).await;
    assert_eq!(world.reply().status, 200, "{options}");
    post(
        world,
        "/api/passkeys/register/complete",
        &json!({
            "challengeId": options["challenge_id"],
            "credential": authenticator.create(&options["public_key"]),
            "label": label,
        }),
    )
    .await;
}

#[given(expr = "a passkey user {string} signed up with a software authenticator")]
async fn passkey_user_signed_up(world: &mut AppWorld, email: String) {
    let authenticator = Authenticator::new();
    let token = sign_up(world, &email, &authenticator).await;
    // The sign-up leaves the account unconfirmed. A passkey is added only to a confirmed account,
    // so the owner follows the link of the confirmation mail before these scenarios go on.
    sqlx::query("UPDATE users SET confirmed = TRUE WHERE lower(email) = lower($1)")
        .bind(&email)
        .execute(&mut world.connect().await)
        .await
        .expect("the account is confirmed");
    world.present_authorization(format!("Bearer {token}"));
    world
        .passkey_registration
        .authenticators
        .insert(email, authenticator);
}

#[when("the signed-in passkey user requests passkey registration options")]
async fn requests_options(world: &mut AppWorld) {
    world
        .send("POST", "/api/passkeys/register/options", None, "")
        .await;
}

#[when(
    expr = "the signed-in passkey user registers a new software authenticator labelled {string}"
)]
async fn registers_a_new_authenticator(world: &mut AppWorld, label: String) {
    register(world, &Authenticator::new(), &label).await;
}

#[when(
    expr = "the signed-in passkey user {string} registers their first software authenticator again"
)]
async fn registers_the_first_authenticator_again(world: &mut AppWorld, email: String) {
    let authenticator = world
        .passkey_registration
        .authenticators
        .remove(&email)
        .expect("the user signed up with an authenticator");
    register(world, &authenticator, "Again").await;
    world
        .passkey_registration
        .authenticators
        .insert(email, authenticator);
}

#[then(expr = "the passkey user {string} should have {int} stored passkeys")]
async fn stored_passkeys(world: &mut AppWorld, email: String, expected: i64) {
    let mut connection = world.connect().await;
    let row = sqlx::query(
        "SELECT COUNT(*) AS stored FROM passkey_credentials p \
         JOIN users u ON p.user_id = u.id::text WHERE lower(u.email) = lower($1)",
    )
    .bind(&email)
    .fetch_one(&mut connection)
    .await
    .expect("the stored passkeys can be counted");
    assert_eq!(row.get::<i64, _>("stored"), expected);
}

#[then(expr = "the stored passkey labelled {string} should exist")]
async fn labelled_passkey_exists(world: &mut AppWorld, label: String) {
    let mut connection = world.connect().await;
    let row = sqlx::query("SELECT COUNT(*) AS stored FROM passkey_credentials WHERE label = $1")
        .bind(&label)
        .fetch_one(&mut connection)
        .await
        .expect("the stored passkeys can be counted");
    assert_eq!(row.get::<i64, _>("stored"), 1);
}
