use std::sync::Arc;

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::Value;
use test_support::id::SequenceUuidGenerator;

use super::*;
use crate::jwt::fixtures::{
    AUDIENCE, ISSUER, NOW, PRIVATE_PEM, PUBLIC_PEM, SESSION_ID, USER_ID, clock, settings,
};

fn issuer() -> JwtIssuer {
    JwtIssuer::new(
        PRIVATE_PEM,
        settings(),
        clock(),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    )
    .expect("the fixture key is valid")
}

fn decode(token: &str) -> Value {
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[AUDIENCE]);
    validation.set_issuer(&[ISSUER]);
    validation.validate_exp = false;
    validation.validate_nbf = false;
    let key = DecodingKey::from_rsa_pem(PUBLIC_PEM).expect("the fixture key is valid");
    jsonwebtoken::decode::<Value>(token, &key, &validation)
        .expect("the token verifies with the public key")
        .claims
}

#[test]
fn a_token_carries_every_claim_of_the_php_service() {
    let token = issuer().issue(USER_ID, SESSION_ID).expect("signs");

    let claims = decode(&token);

    assert_eq!(claims["sub"], USER_ID);
    assert_eq!(claims["iss"], ISSUER);
    assert_eq!(claims["aud"], AUDIENCE);
    assert_eq!(claims["iat"], NOW);
    assert_eq!(claims["nbf"], NOW);
    assert_eq!(claims["exp"], NOW + 900);
    assert_eq!(claims["sid"], SESSION_ID);
    assert_eq!(claims["roles"], serde_json::json!(["ROLE_USER"]));
    assert!(claims["jti"].as_str().is_some_and(|jti| !jti.is_empty()));
}

#[test]
fn every_token_has_its_own_identifier() {
    let issuer = issuer();

    let first = decode(&issuer.issue(USER_ID, SESSION_ID).expect("signs"));
    let second = decode(&issuer.issue(USER_ID, SESSION_ID).expect("signs"));

    assert_ne!(first["jti"], second["jti"]);
}

#[test]
fn the_header_names_rs256() {
    let token = issuer().issue(USER_ID, SESSION_ID).expect("signs");

    let header = jsonwebtoken::decode_header(&token).expect("a header");

    assert_eq!(header.alg, Algorithm::RS256);
}

#[test]
fn a_key_that_is_no_pem_is_refused() {
    let issuer = JwtIssuer::new(
        b"nope",
        settings(),
        clock(),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    );

    assert!(matches!(issuer, Err(KeyError::Private)));
}

#[test]
fn a_clock_before_the_epoch_issues_at_zero() {
    let before = std::time::SystemTime::UNIX_EPOCH - Duration::from_secs(10);
    let issuer = JwtIssuer::new(
        PRIVATE_PEM,
        settings(),
        Arc::new(test_support::clock::FakeClock::at(before)),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    )
    .expect("the fixture key is valid");

    let claims = decode(&issuer.issue(USER_ID, SESSION_ID).expect("signs"));

    assert_eq!(claims["iat"], 0);
}

#[test]
fn the_debug_output_names_the_settings_and_no_key() {
    let shown = format!("{:?}", issuer());

    assert!(shown.contains("JwtIssuer"));
    assert!(shown.contains(ISSUER));
    assert!(!shown.contains("PRIVATE"));
}

#[test]
fn a_service_token_carries_the_role_the_scopes_and_the_token_id() {
    let token = issuer()
        .issue_service(
            "ClientId",
            "token-id",
            &["email", "profile"],
            Duration::from_hours(1),
        )
        .expect("signs");

    let claims = decode(&token);

    assert_eq!(claims["sub"], "ClientId");
    assert_eq!(claims["iss"], ISSUER);
    assert_eq!(claims["aud"], AUDIENCE);
    assert_eq!(claims["iat"], NOW);
    assert_eq!(claims["nbf"], NOW);
    assert_eq!(claims["exp"], NOW + 3600);
    assert_eq!(claims["jti"], "token-id");
    assert_eq!(claims["sid"], "token-id");
    assert_eq!(claims["roles"], serde_json::json!(["ROLE_SERVICE"]));
    assert_eq!(claims["scopes"], serde_json::json!(["email", "profile"]));
}

#[test]
fn the_verifier_accepts_a_service_token_as_a_service_principal() {
    use user_domain::access_token::{AccessTokenVerifier as _, ROLE_SERVICE};

    let token = issuer()
        .issue_service("ClientId", "token-id", &["email"], Duration::from_hours(1))
        .expect("signs");
    let verifier = crate::jwt::JwtVerifier::new(PUBLIC_PEM, settings(), clock())
        .expect("the fixture key is valid");

    let principal = verifier.verify(&token).expect("accepted");

    assert_eq!(principal.subject(), "ClientId");
    assert!(principal.has_role(ROLE_SERVICE));
}
