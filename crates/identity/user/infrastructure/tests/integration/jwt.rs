//! The verifier as the running service uses it: a header that is refused in every way it can be.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use test_support::clock::FakeClock;
use test_support::keys::JWT_PUBLIC_PEM;
use user_domain::access_token::{AccessTokenRejection, AccessTokenVerifier as _};
use user_infrastructure::jwt::{JwtSettings, JwtVerifier};

fn verifier() -> JwtVerifier {
    let settings = JwtSettings {
        issuer: "vilnacrm-user-service".to_owned(),
        audience: "vilnacrm-api".to_owned(),
        ttl: Duration::from_mins(15),
    };
    let now = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap();
    JwtVerifier::new(JWT_PUBLIC_PEM, settings, Arc::new(FakeClock::at(now))).unwrap()
}

fn token(header: &Value) -> String {
    format!("{}.e30.c2ln", URL_SAFE_NO_PAD.encode(header.to_string()))
}

#[test]
fn a_token_of_the_wrong_shape_is_invalid() {
    assert_eq!(verifier().verify("a.b"), Err(AccessTokenRejection::Invalid));
}

#[test]
fn a_header_of_another_algorithm_is_invalid() {
    let token = token(&json!({"alg": "HS256"}));

    assert_eq!(
        verifier().verify(&token),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn headers_in_the_url_safe_alphabet_and_nested_arrays_are_read_and_refused_by_the_signature() {
    let dash = token(&json!({"alg": "RS256", "x": ">>>>>>"}));
    let underscore = token(&json!({"alg": "RS256", "x": "??????"}));
    let nested = token(&json!({"alg": "RS256", "x": [1]}));
    assert!(dash.contains('-'));
    assert!(underscore.contains('_'));

    for token in [dash, underscore, nested] {
        assert_eq!(
            verifier().verify(&token),
            Err(AccessTokenRejection::Invalid)
        );
    }
}
