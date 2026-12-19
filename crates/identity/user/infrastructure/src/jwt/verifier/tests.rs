use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rstest::rstest;
use serde_json::{Value, json};
use test_support::clock::FakeClock;

use super::*;
use crate::jwt::fixtures::{
    NOW, OTHER_PRIVATE_PEM, PUBLIC_PEM, SESSION_ID, USER_ID, claims, clock, set, settings, sign,
    token, with,
};

fn verifier() -> JwtVerifier {
    JwtVerifier::new(PUBLIC_PEM, settings(), clock()).expect("the fixture key is valid")
}

fn part(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}

/// A token whose header and payload are the given JSON and whose signature is junk.
fn forged(header: &Value, payload: &Value) -> String {
    format!("{}.{}.c2lnbmF0dXJl", part(header), part(payload))
}

#[test]
fn a_valid_token_gives_the_principal() {
    let principal = verifier().verify(&token(&claims())).expect("accepted");

    assert_eq!(principal.subject(), USER_ID);
    assert_eq!(principal.session_id(), Some(SESSION_ID));
    assert!(principal.has_role("ROLE_USER"));
}

#[test]
fn a_token_without_roles_is_a_user() {
    let payload = set(with("roles", None), "sid", None);

    let principal = verifier().verify(&token(&payload)).expect("accepted");

    assert_eq!(principal.roles(), ["ROLE_USER".to_owned()]);
}

#[test]
fn a_token_signed_by_another_key_is_invalid() {
    let forged = sign(&claims(), OTHER_PRIVATE_PEM);

    assert_eq!(
        verifier().verify(&forged),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn a_tampered_payload_is_invalid() {
    let genuine = token(&claims());
    let parts: Vec<&str> = genuine.split('.').collect();
    let tampered = format!(
        "{}.{}.{}",
        parts[0],
        part(&with("sub", Some(json!("someone-else")))),
        parts[2]
    );

    assert_eq!(
        verifier().verify(&tampered),
        Err(AccessTokenRejection::Invalid)
    );
}

#[rstest]
#[case::no_dots("notatoken")]
#[case::two_parts("a.b")]
#[case::four_parts("not.a.valid.jwt")]
#[case::empty("")]
#[case::header_is_not_base64("!!!.e30.sig")]
#[case::header_is_empty("..sig")]
fn a_token_of_the_wrong_shape_is_invalid(#[case] token: &str) {
    assert_eq!(verifier().verify(token), Err(AccessTokenRejection::Invalid));
}

#[rstest]
#[case::hs256("HS256")]
#[case::none("none")]
#[case::rs384("RS384")]
#[case::rs512("RS512")]
#[case::lower_case("rs256")]
fn another_algorithm_is_invalid(#[case] algorithm: &str) {
    let token = forged(&json!({"typ": "JWT", "alg": algorithm}), &claims());

    assert_eq!(
        verifier().verify(&token),
        Err(AccessTokenRejection::Invalid)
    );
}

#[rstest]
#[case::missing(json!({"typ": "JWT"}))]
#[case::not_text(json!({"alg": 5}))]
#[case::not_an_object(json!(["RS256"]))]
#[case::too_deep(json!({"alg": "RS256", "x": {"y": {"z": {"w": [1]}}}}))]
fn a_header_without_a_plain_rs256_alg_is_invalid(#[case] header: Value) {
    let token = forged(&header, &claims());

    assert_eq!(
        verifier().verify(&token),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn a_header_that_is_not_json_is_invalid() {
    let token = format!("{}.e30.sig", URL_SAFE_NO_PAD.encode("not json"));

    assert_eq!(
        verifier().verify(&token),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn a_header_nested_four_levels_deep_is_still_read() {
    let header = json!({"alg": "RS256", "x": {"y": {"z": [1]}}});

    // The header passes; the junk signature is what fails.
    assert_eq!(
        verifier().verify(&forged(&header, &claims())),
        Err(AccessTokenRejection::Invalid)
    );
    assert_eq!(nesting(&header), 4);
}

#[test]
fn a_padded_header_is_read_like_an_unpadded_one() {
    let header = json!({"alg": "RS256"}).to_string();
    let padded = format!("{}==.e30.c2ln", URL_SAFE_NO_PAD.encode(&header));

    assert_eq!(check_header(&padded), Ok(()));
}

#[test]
fn a_header_in_the_standard_alphabet_is_read() {
    let json = json!({"alg": "RS256", "x": "??>>"}).to_string();
    let encoded = STANDARD_NO_PAD.encode(&json);
    assert!(encoded.contains('/') || encoded.contains('+'));

    assert_eq!(decode_part(&encoded).expect("decodes"), json.into_bytes());
}

#[test]
fn an_expired_token_is_refused_by_its_claims() {
    let expired = with("exp", Some(json!(NOW - 1)));

    assert_eq!(
        verifier().verify(&token(&expired)),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn a_token_that_is_not_yet_valid_is_refused_by_its_claims() {
    let early = with("nbf", Some(json!(NOW + 3600)));

    assert_eq!(
        verifier().verify(&token(&early)),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn a_signed_token_with_the_wrong_issuer_is_refused_by_its_claims() {
    let wrong = with("iss", Some(json!("wrong-issuer")));

    assert_eq!(
        verifier().verify(&token(&wrong)),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn roles_without_a_session_are_refused_by_their_claims() {
    let wrong = with("sid", None);

    assert_eq!(
        verifier().verify(&token(&wrong)),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn a_signed_payload_that_is_no_object_is_invalid() {
    assert_eq!(
        verifier().verify(&token(&json!("text"))),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn the_time_of_the_clock_decides() {
    let clock = clock();
    let verifier =
        JwtVerifier::new(PUBLIC_PEM, settings(), Arc::<FakeClock>::clone(&clock)).expect("valid");
    let token = token(&claims());

    assert!(verifier.verify(&token).is_ok());
    clock.advance(std::time::Duration::from_mins(15));
    assert_eq!(
        verifier.verify(&token),
        Err(AccessTokenRejection::InvalidClaims)
    );
}

#[test]
fn a_clock_before_the_epoch_reads_as_zero() {
    let before = std::time::SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(10);
    let verifier =
        JwtVerifier::new(PUBLIC_PEM, settings(), Arc::new(FakeClock::at(before))).expect("valid");

    assert_eq!(verifier.now(), 0);
}

#[test]
fn a_key_that_is_no_pem_is_refused() {
    assert!(matches!(
        JwtVerifier::new(b"nope", settings(), clock()),
        Err(KeyError::Public)
    ));
}

#[test]
fn the_debug_output_names_the_settings() {
    let shown = format!("{:?}", verifier());

    assert!(shown.contains("JwtVerifier"));
    assert!(shown.contains("vilnacrm-api"));
}

#[test]
fn the_fixture_leaves_a_payload_that_is_no_object_as_it_is() {
    assert_eq!(set(json!(1), "sub", Some(json!(2))), json!(1));
}

#[rstest]
#[case::wrong_alg(json!({"alg": "HS256"}))]
#[case::missing_alg(json!({"typ": "JWT"}))]
#[case::too_deep(json!({"alg": "RS256", "x": {"y": {"z": {"w": [1]}}}}))]
#[case::too_deep_and_wrong_alg(json!({"alg": "none", "x": {"y": {"z": {"w": [1]}}}}))]
fn the_header_check_refuses_on_its_own(#[case] header: Value) {
    let token = forged(&header, &claims());

    assert_eq!(check_header(&token), Err(AccessTokenRejection::Invalid));
}

#[rstest]
#[case::flat(json!({"alg": "RS256"}))]
#[case::four_levels(json!({"alg": "RS256", "x": {"y": {"z": [1]}}}))]
fn the_header_check_accepts_a_shallow_rs256_header(#[case] header: Value) {
    let token = forged(&header, &claims());

    assert_eq!(check_header(&token), Ok(()));
}
