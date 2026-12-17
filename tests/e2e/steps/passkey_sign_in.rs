//! Steps that sign up and sign in with a software authenticator (`password_reset.feature`), in the
//! PHP wording (`PasskeyContext`).

use std::collections::{BTreeMap, HashMap};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crypto_glue::ecdsa_p256::{
    self, EcdsaP256PrivateKey, EcdsaP256PublicSec1Point, EcdsaP256Signature, EcdsaP256SigningKey,
};
use crypto_glue::traits::Signer as _;
use cucumber::{given, when};
use serde_cbor_2::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::world::AppWorld;

/// The relying party and the origin of the development configuration.
const RP_ID: &str = "localhost";
const ORIGIN: &str = "http://localhost";
/// The flags of the authenticator data: user present, user verified, attested credential data.
const USER_PRESENT_AND_VERIFIED: u8 = 0x01 | 0x04;
const ATTESTED: u8 = 0x40;
/// The model of the authenticator (a made-up AAGUID).
const AAGUID: [u8; 16] = [7; 16];

fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn decode(text: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(text)
        .expect("the options carry unpadded base64url")
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

/// A software authenticator with a P-256 key, as the browser of the PHP scenarios had.
struct Authenticator {
    secret: EcdsaP256PrivateKey,
    credential_id: Vec<u8>,
    user_handle: Vec<u8>,
    counter: u32,
}

impl Authenticator {
    fn new(seed: &str, user_handle: Vec<u8>) -> Self {
        Self {
            secret: ecdsa_p256::new_key(),
            credential_id: sha256(seed.as_bytes())[..16].to_vec(),
            user_handle,
            counter: 0,
        }
    }

    /// The COSE key (RFC 9053) of the public key: `{1: 2, 3: -7, -1: 1, -2: x, -3: y}`.
    fn cose_key(&self) -> Vec<u8> {
        let point = EcdsaP256PublicSec1Point::from(&self.secret.public_key());
        let map: BTreeMap<Cbor, Cbor> = [
            (Cbor::Integer(1), Cbor::Integer(2)),
            (Cbor::Integer(3), Cbor::Integer(-7)),
            (Cbor::Integer(-1), Cbor::Integer(1)),
            (
                Cbor::Integer(-2),
                Cbor::Bytes(point.x().expect("a P-256 point has an x").to_vec()),
            ),
            (
                Cbor::Integer(-3),
                Cbor::Bytes(point.y().expect("a P-256 point has a y").to_vec()),
            ),
        ]
        .into_iter()
        .collect();
        serde_cbor_2::to_vec(&Cbor::Map(map)).expect("a COSE key is CBOR")
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let signing = EcdsaP256SigningKey::from(&self.secret);
        let signature: EcdsaP256Signature = signing.sign(message);
        signature.to_der().as_bytes().to_vec()
    }

    fn client_data(kind: &str, challenge: &str) -> Vec<u8> {
        json!({ "type": kind, "challenge": challenge, "origin": ORIGIN, "crossOrigin": false })
            .to_string()
            .into_bytes()
    }

    fn header(flags: u8, counter: u32) -> Vec<u8> {
        let mut data = sha256(RP_ID.as_bytes());
        data.push(flags);
        data.extend(counter.to_be_bytes());
        data
    }

    /// The `navigator.credentials.create()` answer to `challenge`.
    fn attest(&self, challenge: &str) -> Value {
        let mut data = Self::header(USER_PRESENT_AND_VERIFIED | ATTESTED, 0);
        data.extend(AAGUID);
        data.extend(
            u16::try_from(self.credential_id.len())
                .expect("a credential id is short")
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
        json!({
            "id": encode(&self.credential_id),
            "rawId": encode(&self.credential_id),
            "type": "public-key",
            "response": {
                "attestationObject": encode(&serde_cbor_2::to_vec(&object).expect("CBOR")),
                "clientDataJSON": encode(&Self::client_data("webauthn.create", challenge)),
                "transports": ["internal"],
            },
        })
    }

    /// The `navigator.credentials.get()` answer to `challenge`, with the next counter.
    fn assert(&mut self, challenge: &str) -> Value {
        self.counter = self.counter.saturating_add(1);
        let client_data = Self::client_data("webauthn.get", challenge);
        let data = Self::header(USER_PRESENT_AND_VERIFIED, self.counter);
        let mut signed = data.clone();
        signed.extend(sha256(&client_data));
        json!({
            "id": encode(&self.credential_id),
            "rawId": encode(&self.credential_id),
            "type": "public-key",
            "response": {
                "authenticatorData": encode(&data),
                "clientDataJSON": encode(&client_data),
                "signature": encode(&self.sign(&signed)),
                "userHandle": encode(&self.user_handle),
            },
        })
    }
}

/// The authenticators of a scenario, by the address they signed up with.
#[derive(Default)]
pub(crate) struct PasskeySignInScenario {
    authenticators: HashMap<String, Authenticator>,
}

impl std::fmt::Debug for PasskeySignInScenario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeySignInScenario")
            .field("authenticators", &self.authenticators.len())
            .finish()
    }
}

const JSON: Option<&str> = Some("application/json");

async fn post(world: &mut AppWorld, path: &str, body: &Value) -> Value {
    world.send("POST", path, JSON, &body.to_string()).await;
    world.reply().json()
}

#[given(expr = "a visitor completed passkey sign-up with email {string}")]
async fn completed_sign_up(world: &mut AppWorld, email: String) {
    let options = post(
        world,
        "/api/passkeys/signup/options",
        &json!({"email": email, "initials": "PK"}),
    )
    .await;
    assert_eq!(world.reply().status, 200, "{options}");
    let public_key = &options["public_key"];
    let challenge = public_key["challenge"].as_str().expect("a challenge");
    let user_handle = decode(public_key["user"]["id"].as_str().expect("a user id"));
    let authenticator = Authenticator::new(&email, user_handle);
    let completed = post(
        world,
        "/api/passkeys/signup/complete",
        &json!({
            "challengeId": options["challenge_id"],
            "credential": authenticator.attest(challenge),
        }),
    )
    .await;
    assert_eq!(world.reply().status, 200, "{completed}");
    world
        .passkey_sign_in
        .authenticators
        .insert(email, authenticator);
}

#[when(expr = "the visitor signs in with the passkey registered for {string}")]
async fn signs_in(world: &mut AppWorld, email: String) {
    let options = post(
        world,
        "/api/passkeys/signin/options",
        &json!({"email": email}),
    )
    .await;
    assert_eq!(world.reply().status, 200, "{options}");
    let challenge = options["public_key"]["challenge"]
        .as_str()
        .expect("a challenge");
    let credential = world
        .passkey_sign_in
        .authenticators
        .get_mut(&email)
        .unwrap_or_else(|| panic!("no passkey was registered for {email}"))
        .assert(challenge);
    post(
        world,
        "/api/passkeys/signin/complete",
        &json!({"challengeId": options["challenge_id"], "credential": credential}),
    )
    .await;
}
