//! The verifier of presented access tokens.

use std::sync::Arc;
use std::time::UNIX_EPOCH;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::Value;
use shared_domain::Clock;
use user_domain::access_token::{AccessTokenRejection, AccessTokenVerifier, Principal};

use super::claims::{self, Expectation};
use super::{JwtSettings, KeyError, keys};

/// How deep the JSON of a token header may nest (PHP `JWT_HEADER_DEPTH_LIMIT`).
const HEADER_DEPTH_LIMIT: usize = 4;

/// Verifies RS256 tokens with the mounted public key.
pub struct JwtVerifier {
    key: DecodingKey,
    settings: JwtSettings,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for JwtVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("JwtVerifier")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl JwtVerifier {
    /// A verifier over the PEM public key `public_pem`.
    ///
    /// # Errors
    ///
    /// Returns [`KeyError::Public`] when the key cannot be read.
    pub fn new(
        public_pem: &[u8],
        settings: JwtSettings,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, KeyError> {
        Ok(Self {
            key: keys::decoding(public_pem)?,
            settings,
            clock,
        })
    }

    /// The seconds since the epoch of the clock; a clock before the epoch reads as zero.
    fn now(&self) -> i64 {
        self.clock
            .now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
            .unwrap_or(0)
    }

    /// The payload of a token whose signature matches; the time claims are judged by
    /// [`claims::principal`], not here.
    fn payload(&self, token: &str) -> Result<Value, AccessTokenRejection> {
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.validate_aud = false;
        validation.required_spec_claims.clear();
        jsonwebtoken::decode::<Value>(token, &self.key, &validation)
            .map(|data| data.claims)
            .ok()
            .ok_or(AccessTokenRejection::Invalid)
    }
}

impl AccessTokenVerifier for JwtVerifier {
    fn verify(&self, token: &str) -> Result<Principal, AccessTokenRejection> {
        check_header(token)?;
        let payload = self.payload(token)?;
        claims::principal(
            &payload,
            &Expectation {
                issuer: &self.settings.issuer,
                audience: &self.settings.audience,
                now: self.now(),
            },
        )
    }
}

/// The header must be three dot-separated parts, a JSON object of at most four levels whose `alg`
/// is exactly `RS256`.
fn check_header(token: &str) -> Result<(), AccessTokenRejection> {
    let mut parts = token.split('.');
    let (Some(header), Some(_payload), Some(_signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(AccessTokenRejection::Invalid);
    };
    let json = decode_part(header)?;
    let parsed: Value =
        serde_json::from_slice(&json).map_err(|_error| AccessTokenRejection::Invalid)?;
    let algorithm = parsed.as_object().and_then(|object| object.get("alg"));
    if nesting(&parsed) <= HEADER_DEPTH_LIMIT && algorithm.and_then(Value::as_str) == Some("RS256")
    {
        Ok(())
    } else {
        Err(AccessTokenRejection::Invalid)
    }
}

/// The bytes of a base64 part in either alphabet, with or without padding; an empty result is
/// refused.
fn decode_part(part: &str) -> Result<Vec<u8>, AccessTokenRejection> {
    let standard: String = part
        .trim_end_matches('=')
        .chars()
        .map(|character| match character {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    STANDARD_NO_PAD
        .decode(standard)
        .ok()
        .filter(|bytes| !bytes.is_empty())
        .ok_or(AccessTokenRejection::Invalid)
}

/// The depth of nested arrays and objects; a scalar has none.
fn nesting(value: &Value) -> usize {
    let deepest = |children: &mut dyn Iterator<Item = &Value>| {
        children.map(nesting).max().unwrap_or(0).saturating_add(1)
    };
    match value {
        Value::Array(list) => deepest(&mut list.iter()),
        Value::Object(map) => deepest(&mut map.values()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => 0,
    }
}

#[cfg(test)]
mod tests;
