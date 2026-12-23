//! A software authenticator with a P-256 key that answers creation options with an attestation of
//! the format `none`, as the one of the end-to-end steps does.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crypto_glue::ecdsa_p256::{self, EcdsaP256PrivateKey, EcdsaP256PublicSec1Point};
use serde_cbor_2::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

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
    pub(crate) fn new() -> Self {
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
    pub(crate) fn create(&self, options: &Value) -> Value {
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
