use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crypto_glue::ecdsa_p256::{
    self, EcdsaP256PrivateKey, EcdsaP256PublicSec1Point, EcdsaP256Signature, EcdsaP256SigningKey,
};
use crypto_glue::traits::Signer as _;
use serde_cbor_2::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use user_domain::passkey::{
    ASSERTION_REQUIRED, ATTESTATION_REQUIRED, Backup, ChallengeContext, INVALID_PAYLOAD,
    PasskeyChallenge, PasskeyError, PasskeyPurpose, PasskeyRecord, PasskeyVerifier as _,
    StartedCeremony,
};
use uuid::Uuid;
use webauthn_rs_core::proto::{COSEAlgorithm, COSEEC2Key, COSEKey, COSEKeyType, ECDSACurve};

use super::{
    PasskeyConfiguration, PasskeySettings, WebauthnPasskeys, cose, php_record, read_aaguid,
};

const RP_ID: &str = "example.com";
const ORIGIN: &str = "https://example.com";
const USER_ID: &str = "0192a3b4-0000-7000-8000-000000000001";
const AAGUID: [u8; 16] = [
    0xAD, 0xCE, 0x00, 0x02, 0x35, 0xBC, 0xC6, 0x0A, 0x64, 0x8B, 0x0B, 0x25, 0xF1, 0xF0, 0x55, 0x03,
];
const USER_PRESENT: u8 = 0x01;
const USER_VERIFIED: u8 = 0x04;
const BACKUP_ELIGIBLE: u8 = 0x08;
const BACKUP_STATUS: u8 = 0x10;
const ATTESTED: u8 = 0x40;

fn passkeys() -> WebauthnPasskeys {
    let allowed = vec![ORIGIN.to_owned()];
    let configuration = PasskeyConfiguration::create(&PasskeySettings {
        rp_id: RP_ID,
        rp_name: "VilnaCRM User Service",
        allowed_origins: &allowed,
        timeout: Duration::from_mins(5),
        challenge_ttl: Duration::from_mins(4),
        production: true,
    })
    .unwrap();
    WebauthnPasskeys::new(&configuration)
}

fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

/// A software authenticator with a P-256 key.
struct Authenticator {
    secret: EcdsaP256PrivateKey,
    credential_id: Vec<u8>,
}

impl Authenticator {
    fn new() -> Self {
        Self {
            secret: ecdsa_p256::new_key(),
            credential_id: sha256(b"credential")[..16].to_vec(),
        }
    }

    fn cose_key(&self) -> COSEKey {
        let point = EcdsaP256PublicSec1Point::from(&self.secret.public_key());
        COSEKey {
            type_: COSEAlgorithm::ES256,
            key: COSEKeyType::EC_EC2(COSEEC2Key {
                curve: ECDSACurve::SECP256R1,
                x: point.x().unwrap().to_vec(),
                y: point.y().unwrap().to_vec(),
            }),
        }
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let signing = EcdsaP256SigningKey::from(&self.secret);
        let signature: EcdsaP256Signature = signing.sign(message);
        signature.to_der().as_bytes().to_vec()
    }

    fn client_data(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
        json!({ "type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false })
            .to_string()
            .into_bytes()
    }

    fn header(rp_id: &str, flags: u8, counter: u32) -> Vec<u8> {
        let mut data = sha256(rp_id.as_bytes());
        data.push(flags);
        data.extend(counter.to_be_bytes());
        data
    }

    /// The JSON of `navigator.credentials.create()` answering `challenge`.
    fn attest(&self, challenge: &str, origin: &str, rp_id: &str, flags: u8) -> String {
        let mut data = Self::header(rp_id, flags | ATTESTED, 0);
        data.extend(AAGUID);
        data.extend(
            u16::try_from(self.credential_id.len())
                .unwrap()
                .to_be_bytes(),
        );
        data.extend(&self.credential_id);
        data.extend(cose::encode(&self.cose_key()).unwrap());
        let object = Cbor::Map(
            [
                (Cbor::Text("fmt".to_owned()), Cbor::Text("none".to_owned())),
                (
                    Cbor::Text("attStmt".to_owned()),
                    Cbor::Map(std::collections::BTreeMap::new()),
                ),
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
                "attestationObject": encode(&serde_cbor_2::to_vec(&object).unwrap()),
                "clientDataJSON": encode(&Self::client_data("webauthn.create", challenge, origin)),
                "transports": ["internal", "hybrid", "smart-card"],
            },
        })
        .to_string()
    }

    /// The JSON of `navigator.credentials.get()` answering `challenge`.
    fn assert(&self, challenge: &str, shape: &Assertion<'_>) -> String {
        let client_data = Self::client_data("webauthn.get", challenge, shape.origin);
        let data = Self::header(RP_ID, shape.flags, shape.counter);
        let mut signed = data.clone();
        signed.extend(sha256(&client_data));
        let mut response = json!({
            "authenticatorData": encode(&data),
            "clientDataJSON": encode(&client_data),
            "signature": encode(&self.sign(&signed)),
        });
        if let Some(handle) = shape.user_handle {
            response["userHandle"] = Value::String(encode(handle));
        }
        json!({
            "id": encode(&self.credential_id),
            "rawId": encode(&self.credential_id),
            "type": "public-key",
            "response": response,
        })
        .to_string()
    }
}

/// What an assertion looks like.
struct Assertion<'a> {
    origin: &'a str,
    flags: u8,
    counter: u32,
    user_handle: Option<&'a [u8]>,
}

impl Assertion<'_> {
    const fn verified(counter: u32) -> Self {
        Self {
            origin: ORIGIN,
            flags: USER_PRESENT | USER_VERIFIED,
            counter,
            user_handle: None,
        }
    }
}

fn challenge_of(
    ceremony: StartedCeremony,
    purpose: PasskeyPurpose,
    user_id: Option<&str>,
) -> PasskeyChallenge {
    PasskeyChallenge::issue(
        "01CHALLENGE".to_owned(),
        purpose,
        ceremony,
        SystemTime::UNIX_EPOCH,
        Duration::from_mins(4),
    )
    .with_context(ChallengeContext {
        user_id: user_id.map(str::to_owned),
        ..ChallengeContext::default()
    })
}

fn registration(
    passkeys: &WebauthnPasskeys,
    existing: &[PasskeyRecord],
) -> (StartedCeremony, PasskeyChallenge) {
    let ceremony = passkeys
        .start_registration("user@example.com", USER_ID, "A User", existing)
        .unwrap();
    let challenge = challenge_of(
        ceremony.clone(),
        PasskeyPurpose::Registration,
        Some(USER_ID),
    );
    (ceremony, challenge)
}

/// A registered credential of `authenticator`, registered with the extra `flags`.
fn registered_with(
    passkeys: &WebauthnPasskeys,
    authenticator: &Authenticator,
    flags: u8,
) -> PasskeyRecord {
    let (ceremony, challenge) = registration(passkeys, &[]);
    let credential = authenticator.attest(
        &ceremony.challenge,
        ORIGIN,
        RP_ID,
        USER_PRESENT | USER_VERIFIED | flags,
    );
    passkeys
        .verify_attestation(&challenge, &credential)
        .unwrap()
}

fn registered(passkeys: &WebauthnPasskeys, authenticator: &Authenticator) -> PasskeyRecord {
    registered_with(passkeys, authenticator, 0)
}

fn authentication(
    passkeys: &WebauthnPasskeys,
    existing: &[PasskeyRecord],
    user_id: Option<&str>,
) -> (StartedCeremony, PasskeyChallenge) {
    let ceremony = passkeys.start_authentication(existing).unwrap();
    let challenge = challenge_of(ceremony.clone(), PasskeyPurpose::Authentication, user_id);
    (ceremony, challenge)
}

fn options(ceremony: &StartedCeremony) -> Value {
    serde_json::from_str(&ceremony.options).unwrap()
}

#[test]
fn the_registration_options_are_those_of_the_php_service() {
    let passkeys = passkeys();
    let existing = registered(&passkeys, &Authenticator::new());

    let (ceremony, _challenge) = registration(&passkeys, std::slice::from_ref(&existing));
    let options = options(&ceremony);

    assert_eq!(
        options["rp"],
        json!({ "name": "VilnaCRM User Service", "id": RP_ID })
    );
    assert_eq!(
        options["user"],
        json!({
            "id": encode(USER_ID.as_bytes()),
            "name": "user@example.com",
            "displayName": "A User",
        })
    );
    assert_eq!(options["challenge"], ceremony.challenge);
    assert_eq!(
        options["pubKeyCredParams"],
        json!([
            { "type": "public-key", "alg": -7 },
            { "type": "public-key", "alg": -257 },
        ])
    );
    assert_eq!(options["attestation"], "none");
    assert_eq!(options["timeout"], 300_000);
    let selection = &options["authenticatorSelection"];
    assert_eq!(selection["residentKey"], "required");
    assert_eq!(selection["requireResidentKey"], true);
    assert_eq!(selection["userVerification"], "required");
    assert!(selection.get("authenticatorAttachment").is_none());
    assert_eq!(
        options["excludeCredentials"],
        json!([{ "type": "public-key", "id": encode(&existing_id(&existing)) }])
    );
}

fn existing_id(record: &PasskeyRecord) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(&record.credential_id).unwrap()
}

#[test]
fn a_registration_without_credentials_excludes_none() {
    let (ceremony, _challenge) = registration(&passkeys(), &[]);

    assert_eq!(options(&ceremony)["excludeCredentials"], json!([]));
}

#[test]
fn every_ceremony_has_a_fresh_challenge_of_32_bytes() {
    let passkeys = passkeys();

    let (first, _first) = registration(&passkeys, &[]);
    let (second, _second) = registration(&passkeys, &[]);

    assert_ne!(first.challenge, second.challenge);
    assert_eq!(URL_SAFE_NO_PAD.decode(&first.challenge).unwrap().len(), 32);
}

#[test]
fn the_sign_in_options_ask_for_user_verification_without_transports() {
    let passkeys = passkeys();
    let record = registered(&passkeys, &Authenticator::new());

    let (ceremony, _challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let options = options(&ceremony);

    assert_eq!(options["rpId"], RP_ID);
    assert_eq!(options["userVerification"], "required");
    assert_eq!(options["timeout"], 300_000);
    assert_eq!(options["challenge"], ceremony.challenge);
    assert_eq!(
        options["allowCredentials"],
        json!([{ "type": "public-key", "id": encode(&existing_id(&record)) }])
    );
}

#[test]
fn the_sign_in_options_of_a_user_without_credentials_allow_none() {
    let (ceremony, _challenge) = authentication(&passkeys(), &[], None);

    assert_eq!(options(&ceremony)["allowCredentials"], json!([]));
}

#[test]
fn the_challenge_lives_as_long_as_the_configuration_says() {
    assert_eq!(passkeys().challenge_ttl(), Duration::from_mins(4));
}

#[test]
fn a_registration_without_a_display_name_cannot_be_built() {
    let result = passkeys().start_registration("user@example.com", USER_ID, "", &[]);

    assert_eq!(result.unwrap_err(), PasskeyError::Internal);
}

fn broken(record: &PasskeyRecord) -> PasskeyRecord {
    PasskeyRecord {
        credential_id: "***".to_owned(),
        ..record.clone()
    }
}

#[test]
fn credentials_that_cannot_be_listed_are_a_fault_of_the_service() {
    let passkeys = passkeys();
    let record = registered(&passkeys, &Authenticator::new());

    assert_eq!(
        passkeys
            .start_registration("user@example.com", USER_ID, "A User", &[broken(&record)])
            .unwrap_err(),
        PasskeyError::Internal
    );
    assert_eq!(
        passkeys
            .start_authentication(&[broken(&record)])
            .unwrap_err(),
        PasskeyError::Internal
    );
    let no_key = PasskeyRecord {
        public_key: vec![1, 2, 3],
        ..record
    };
    assert_eq!(
        passkeys.start_authentication(&[no_key]).unwrap_err(),
        PasskeyError::Internal
    );
}

#[test]
fn a_verified_registration_leaves_the_record_to_store() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let (ceremony, challenge) = registration(&passkeys, &[]);
    let credential = authenticator.attest(
        &ceremony.challenge,
        ORIGIN,
        RP_ID,
        USER_PRESENT | USER_VERIFIED | BACKUP_ELIGIBLE,
    );

    let record = passkeys
        .verify_attestation(&challenge, &credential)
        .unwrap();

    assert_eq!(record.credential_id, encode(&authenticator.credential_id));
    assert_eq!(
        cose::decode(&record.public_key),
        Some(authenticator.cose_key())
    );
    assert_eq!(record.sign_count, 0);
    assert_eq!(record.transports, ["internal", "hybrid"]);
    assert_eq!(record.aaguid, Uuid::from_bytes(AAGUID));
    assert_eq!(record.attestation_type, "none");
    assert_eq!(
        record.backup,
        Backup {
            eligible: true,
            status: false
        }
    );
    assert!(record.uv_initialized);
    assert_eq!(record.user_handle, USER_ID.as_bytes());
}

#[test]
fn a_registration_for_a_sign_up_without_a_user_has_an_empty_user_handle() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let (ceremony, _challenge) = registration(&passkeys, &[]);
    let challenge = challenge_of(ceremony.clone(), PasskeyPurpose::SignUp, None);
    let credential = authenticator.attest(
        &ceremony.challenge,
        ORIGIN,
        RP_ID,
        USER_PRESENT | USER_VERIFIED,
    );

    let record = passkeys
        .verify_attestation(&challenge, &credential)
        .unwrap();

    assert_eq!(record.user_handle, Vec::<u8>::new());
}

#[test]
fn a_registration_that_does_not_verify_is_rejected() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let (ceremony, challenge) = registration(&passkeys, &[]);
    let good = USER_PRESENT | USER_VERIFIED;
    let wrong_challenge = encode(&[7; 32]);

    for credential in [
        authenticator.attest(&ceremony.challenge, "https://evil.example", RP_ID, good),
        authenticator.attest(&ceremony.challenge, ORIGIN, "evil.example", good),
        authenticator.attest(&wrong_challenge, ORIGIN, RP_ID, good),
        authenticator.attest(&ceremony.challenge, ORIGIN, RP_ID, USER_PRESENT),
        authenticator.attest(&ceremony.challenge, ORIGIN, RP_ID, USER_VERIFIED),
    ] {
        assert_eq!(
            passkeys
                .verify_attestation(&challenge, &credential)
                .unwrap_err(),
            PasskeyError::Rejected
        );
    }
}

#[test]
fn a_registration_against_a_state_that_is_not_one_is_rejected() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let (ceremony, challenge) = registration(&passkeys, &[]);
    let credential = authenticator.attest(
        &ceremony.challenge,
        ORIGIN,
        RP_ID,
        USER_PRESENT | USER_VERIFIED,
    );
    let challenge = PasskeyChallenge {
        state: "{}".to_owned(),
        ..challenge
    };

    assert_eq!(
        passkeys
            .verify_attestation(&challenge, &credential)
            .unwrap_err(),
        PasskeyError::Rejected
    );
}

#[test]
fn a_payload_of_the_wrong_kind_or_shape_is_a_bad_request() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = registration(&passkeys, &[]);
    let attestation = authenticator.attest(&ceremony.challenge, ORIGIN, RP_ID, USER_PRESENT);
    let assertion = authenticator.assert(&ceremony.challenge, &Assertion::verified(1));

    assert_eq!(
        passkeys
            .verify_attestation(&challenge, &assertion)
            .unwrap_err(),
        PasskeyError::BadRequest(ATTESTATION_REQUIRED)
    );
    assert_eq!(
        passkeys
            .verify_assertion(&challenge, &attestation, &record)
            .unwrap_err(),
        PasskeyError::BadRequest(ASSERTION_REQUIRED)
    );
    for payload in ["not json", "{}", r#"{"response":{}}"#, r#"{"response":5}"#] {
        assert_eq!(
            passkeys
                .verify_attestation(&challenge, payload)
                .unwrap_err(),
            PasskeyError::BadRequest(INVALID_PAYLOAD)
        );
        assert_eq!(
            passkeys
                .verify_assertion(&challenge, payload, &record)
                .unwrap_err(),
            PasskeyError::BadRequest(INVALID_PAYLOAD)
        );
    }
    let incomplete =
        r#"{"id":"a","rawId":"a","type":"public-key","response":{"attestationObject":"AA"}}"#;
    assert_eq!(
        passkeys
            .verify_attestation(&challenge, incomplete)
            .unwrap_err(),
        PasskeyError::BadRequest(INVALID_PAYLOAD)
    );
    let incomplete =
        r#"{"id":"a","rawId":"a","type":"public-key","response":{"authenticatorData":"AA"}}"#;
    assert_eq!(
        passkeys
            .verify_assertion(&challenge, incomplete, &record)
            .unwrap_err(),
        PasskeyError::BadRequest(INVALID_PAYLOAD)
    );
}

#[test]
fn the_credential_id_is_the_unpadded_base64url_of_the_raw_id() {
    let passkeys = passkeys();

    let id = passkeys
        .credential_id(r#"{"rawId":"AQID","id":"AQID"}"#)
        .unwrap();
    let padded = passkeys.credential_id(r#"{"rawId":"-_8="}"#).unwrap();

    assert_eq!(id, "AQID");
    assert_eq!(padded, "-_8");
    for payload in ["not json", "{}", r#"{"rawId":5}"#, r#"{"rawId":"***"}"#] {
        assert_eq!(
            passkeys.credential_id(payload).unwrap_err(),
            PasskeyError::BadRequest(INVALID_PAYLOAD)
        );
    }
}

#[test]
fn a_sign_in_advances_the_counter_and_keeps_the_rest_of_the_record() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(5));

    let signed_in = passkeys
        .verify_assertion(&challenge, &credential, &record)
        .unwrap();

    assert_eq!(signed_in.sign_count, 5);
    assert_eq!(
        signed_in,
        PasskeyRecord {
            sign_count: 5,
            ..record
        }
    );
}

#[test]
fn a_sign_in_takes_over_the_backup_flags_of_the_authenticator() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered_with(&passkeys, &authenticator, BACKUP_ELIGIBLE);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let credential = authenticator.assert(
        &ceremony.challenge,
        &Assertion {
            flags: USER_PRESENT | USER_VERIFIED | BACKUP_ELIGIBLE | BACKUP_STATUS,
            ..Assertion::verified(1)
        },
    );

    let signed_in = passkeys
        .verify_assertion(&challenge, &credential, &record)
        .unwrap();

    assert_eq!(
        signed_in.backup,
        Backup {
            eligible: true,
            status: true
        }
    );
}

#[test]
fn a_sign_in_that_does_not_verify_is_rejected() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let wrong_challenge = encode(&[9; 32]);
    let unverified = Assertion {
        flags: USER_PRESENT,
        ..Assertion::verified(1)
    };
    let foreign_origin = Assertion {
        origin: "https://evil.example",
        ..Assertion::verified(1)
    };
    let other = Authenticator::new();
    let cases = [
        authenticator.assert(&wrong_challenge, &Assertion::verified(1)),
        authenticator.assert(&ceremony.challenge, &unverified),
        authenticator.assert(&ceremony.challenge, &foreign_origin),
        other.assert(&ceremony.challenge, &Assertion::verified(1)),
    ];

    for credential in cases {
        assert_eq!(
            passkeys
                .verify_assertion(&challenge, &credential, &record)
                .unwrap_err(),
            PasskeyError::Rejected
        );
    }
}

#[test]
fn a_counter_that_does_not_advance_is_a_cloned_authenticator_and_is_rejected() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = PasskeyRecord {
        sign_count: 10,
        ..registered(&passkeys, &authenticator)
    };
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);

    for counter in [9, 10] {
        let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(counter));

        assert_eq!(
            passkeys
                .verify_assertion(&challenge, &credential, &record)
                .unwrap_err(),
            PasskeyError::Rejected
        );
    }
}

#[test]
fn an_authenticator_without_a_counter_keeps_signing_in() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(0));

    let signed_in = passkeys
        .verify_assertion(&challenge, &credential, &record)
        .unwrap();

    assert_eq!(signed_in.sign_count, 0);
}

#[test]
fn a_challenge_for_a_user_only_signs_in_that_users_credential() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, mine) = authentication(&passkeys, std::slice::from_ref(&record), Some(USER_ID));
    let theirs = PasskeyChallenge {
        context: ChallengeContext {
            user_id: Some("someone-else".to_owned()),
            ..ChallengeContext::default()
        },
        ..mine.clone()
    };
    let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(1));

    assert!(
        passkeys
            .verify_assertion(&mine, &credential, &record)
            .is_ok()
    );
    assert_eq!(
        passkeys
            .verify_assertion(&theirs, &credential, &record)
            .unwrap_err(),
        PasskeyError::Rejected
    );
}

#[test]
fn the_user_handle_the_authenticator_returns_must_be_the_owners() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let owned = Assertion {
        user_handle: Some(USER_ID.as_bytes()),
        ..Assertion::verified(1)
    };
    let foreign = Assertion {
        user_handle: Some(b"someone-else"),
        ..Assertion::verified(1)
    };

    assert!(
        passkeys
            .verify_assertion(
                &challenge,
                &authenticator.assert(&ceremony.challenge, &owned),
                &record
            )
            .is_ok()
    );
    assert_eq!(
        passkeys
            .verify_assertion(
                &challenge,
                &authenticator.assert(&ceremony.challenge, &foreign),
                &record
            )
            .unwrap_err(),
        PasskeyError::Rejected
    );
}

#[test]
fn a_sign_in_against_a_state_or_a_key_that_is_unusable_is_rejected() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(1));
    let no_state = PasskeyChallenge {
        state: "{}".to_owned(),
        ..challenge.clone()
    };
    let no_key = PasskeyRecord {
        public_key: vec![1, 2, 3],
        ..record.clone()
    };

    assert_eq!(
        passkeys
            .verify_assertion(&no_state, &credential, &record)
            .unwrap_err(),
        PasskeyError::Rejected
    );
    assert_eq!(
        passkeys
            .verify_assertion(&challenge, &credential, &no_key)
            .unwrap_err(),
        PasskeyError::Rejected
    );
}

#[test]
fn a_credential_the_php_service_stored_signs_in_without_the_user_doing_anything() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let php_record = json!({
        "publicKeyCredentialId": encode(&authenticator.credential_id),
        "type": "public-key",
        "transports": ["internal"],
        "attestationType": "none",
        "trustPath": { "type": "Webauthn\\TrustPath\\EmptyTrustPath" },
        "aaguid": Uuid::from_bytes(AAGUID).to_string(),
        "credentialPublicKey": encode(&cose::encode(&authenticator.cose_key()).unwrap()),
        "userHandle": encode(USER_ID.as_bytes()),
        "counter": 7,
    })
    .to_string();
    let imported = php_record::import(&php_record).unwrap();
    let (ceremony, challenge) =
        authentication(&passkeys, std::slice::from_ref(&imported), Some(USER_ID));
    let credential = authenticator.assert(&ceremony.challenge, &Assertion::verified(8));

    let signed_in = passkeys
        .verify_assertion(&challenge, &credential, &imported)
        .unwrap();

    assert_eq!(signed_in.sign_count, 8);
    assert_eq!(
        options(&ceremony)["allowCredentials"][0]["id"],
        imported.credential_id
    );
}

#[test]
fn the_aaguid_is_read_from_the_authenticator_data_or_is_nil() {
    let with = |data: Vec<u8>| {
        serde_cbor_2::to_vec(&Cbor::Map(
            std::iter::once((Cbor::Text("authData".to_owned()), Cbor::Bytes(data))).collect(),
        ))
        .unwrap()
    };
    let mut data = vec![0; 37];
    data.extend(AAGUID);

    assert_eq!(read_aaguid(&with(data)), Some(Uuid::from_bytes(AAGUID)));
    assert_eq!(read_aaguid(&with(vec![0; 40])), None);
    assert_eq!(read_aaguid(b"not cbor"), None);
    assert_eq!(
        read_aaguid(&serde_cbor_2::to_vec(&Cbor::Integer(1)).unwrap()),
        None
    );
    assert_eq!(
        read_aaguid(&serde_cbor_2::to_vec(&Cbor::Map(std::collections::BTreeMap::new())).unwrap()),
        None
    );
    assert_eq!(
        read_aaguid(
            &serde_cbor_2::to_vec(&Cbor::Map(
                std::iter::once((Cbor::Text("authData".to_owned()), Cbor::Integer(1))).collect()
            ))
            .unwrap()
        ),
        None
    );
}

#[test]
fn a_credential_may_become_eligible_for_backup_but_never_backed_up_without_being_eligible() {
    let passkeys = passkeys();
    let authenticator = Authenticator::new();
    let record = registered(&passkeys, &authenticator);
    let (ceremony, challenge) = authentication(&passkeys, std::slice::from_ref(&record), None);
    let upgrade = Assertion {
        flags: USER_PRESENT | USER_VERIFIED | BACKUP_ELIGIBLE,
        ..Assertion::verified(1)
    };
    let inconsistent = Assertion {
        flags: USER_PRESENT | USER_VERIFIED | BACKUP_STATUS,
        ..Assertion::verified(1)
    };

    let upgraded = passkeys
        .verify_assertion(
            &challenge,
            &authenticator.assert(&ceremony.challenge, &upgrade),
            &record,
        )
        .unwrap();

    assert!(upgraded.backup.eligible);
    assert_eq!(
        passkeys
            .verify_assertion(
                &challenge,
                &authenticator.assert(&ceremony.challenge, &inconsistent),
                &record
            )
            .unwrap_err(),
        PasskeyError::Rejected
    );
}
