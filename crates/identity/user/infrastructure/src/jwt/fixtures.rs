//! Keys, clock and token forging shared by the tests of the JWT adapters.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use test_support::clock::FakeClock;

use super::JwtSettings;

pub(super) use test_support::keys::{
    JWT_PRIVATE_PEM as PRIVATE_PEM, JWT_PUBLIC_PEM as PUBLIC_PEM, OTHER_PRIVATE_PEM,
};

/// The instant of every test: 2027-01-15T08:00:00Z.
pub(super) const NOW: u64 = 1_800_000_000;

/// [`NOW`] as the signed number of the claim rules.
pub(super) const NOW_SECONDS: i64 = 1_800_000_000;

pub(super) const ISSUER: &str = "vilnacrm-user-service";
pub(super) const AUDIENCE: &str = "vilnacrm-api";
pub(super) const USER_ID: &str = "0194a2b4-6c1e-7d3a-9f21-5b8c4d2e1a07";
pub(super) const SESSION_ID: &str = "0194a2b4-6c1e-7d3a-9f21-5b8c4d2e1a99";

pub(super) fn settings() -> JwtSettings {
    JwtSettings {
        issuer: ISSUER.to_owned(),
        audience: AUDIENCE.to_owned(),
        ttl: Duration::from_mins(15),
    }
}

pub(super) fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(NOW))
            .expect("a valid instant"),
    ))
}

/// The claims of a valid first-party token issued at [`NOW`].
pub(super) fn claims() -> Value {
    json!({
        "sub": USER_ID,
        "iss": ISSUER,
        "aud": AUDIENCE,
        "exp": NOW + 900,
        "iat": NOW,
        "nbf": NOW,
        "jti": "jti-1",
        "sid": SESSION_ID,
        "roles": ["ROLE_USER"],
    })
}

/// `payload` with `name` replaced by `value`, or removed when `value` is `None`.
pub(super) fn set(mut payload: Value, name: &str, value: Option<Value>) -> Value {
    if let Some(object) = payload.as_object_mut() {
        match value {
            Some(value) => object.insert(name.to_owned(), value),
            None => object.remove(name),
        };
    }
    payload
}

/// The valid claims with `name` replaced by `value`, or removed when `value` is `None`.
pub(super) fn with(name: &str, value: Option<Value>) -> Value {
    set(claims(), name, value)
}

/// A token over `claims` signed with `pem` under an RS256 header.
pub(super) fn sign(claims: &Value, pem: &[u8]) -> String {
    let key = EncodingKey::from_rsa_pem(pem).expect("the fixture key is valid");
    jsonwebtoken::encode(&Header::new(Algorithm::RS256), claims, &key).expect("signing works")
}

/// A token over `claims` signed with the key of the fixtures.
pub(super) fn token(claims: &Value) -> String {
    sign(claims, PRIVATE_PEM)
}
