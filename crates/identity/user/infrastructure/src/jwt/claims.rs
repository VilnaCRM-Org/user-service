//! The claim rules of a verified token, in the order of the PHP `AccessTokenValidator`.

use serde_json::{Map, Value};
use user_domain::access_token::{AccessTokenRejection, Principal, ROLE_USER};

/// What a token must say about its issuer and audience, and the time it is judged at.
pub(super) struct Expectation<'a> {
    pub(super) issuer: &'a str,
    pub(super) audience: &'a str,
    /// Seconds since the epoch.
    pub(super) now: i64,
}

type Claims = Map<String, Value>;

/// The principal of `payload`, or why the claims are not acceptable.
///
/// A payload that is not a JSON object is [`AccessTokenRejection::Invalid`]; an object that fails
/// a claim rule is [`AccessTokenRejection::InvalidClaims`].
pub(super) fn principal(
    payload: &Value,
    expected: &Expectation<'_>,
) -> Result<Principal, AccessTokenRejection> {
    let claims = match payload {
        Value::Object(claims) => claims,
        Value::Array(_) => return Err(rejected()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(AccessTokenRejection::Invalid);
        }
    };
    check_time(claims, expected.now)?;
    check_issuer(claims, expected.issuer)?;
    check_audience(claims, expected.audience)?;
    check_session_binding(claims)?;
    Ok(
        Principal::new(subject(claims)?, session_id(claims)?, roles(claims)?)
            .with_scopes(scopes(claims)),
    )
}

const fn rejected() -> AccessTokenRejection {
    AccessTokenRejection::InvalidClaims
}

/// `nbf` and `exp` must be integers; the token is valid from `nbf` (inclusive) until `exp`
/// (exclusive).
fn check_time(claims: &Claims, now: i64) -> Result<(), AccessTokenRejection> {
    let not_before = timestamp(claims, "nbf")?;
    let expires_at = timestamp(claims, "exp")?;
    if not_before > now || expires_at <= now {
        return Err(rejected());
    }
    Ok(())
}

fn timestamp(claims: &Claims, name: &str) -> Result<i64, AccessTokenRejection> {
    claims
        .get(name)
        .and_then(Value::as_i64)
        .ok_or_else(rejected)
}

/// `iss` must be the expected string; an array or any other type is refused.
fn check_issuer(claims: &Claims, expected: &str) -> Result<(), AccessTokenRejection> {
    match claims.get("iss").and_then(Value::as_str) {
        Some(issuer) if issuer == expected => Ok(()),
        _ => Err(rejected()),
    }
}

/// `aud` is the expected string, or a non-empty array of non-empty strings that holds it.
fn check_audience(claims: &Claims, expected: &str) -> Result<(), AccessTokenRejection> {
    let accepted = match claims.get("aud") {
        Some(Value::String(audience)) => audience == expected,
        Some(Value::Array(audiences)) => audiences_hold(audiences, expected),
        _ => false,
    };
    if accepted { Ok(()) } else { Err(rejected()) }
}

fn audiences_hold(audiences: &[Value], expected: &str) -> bool {
    let all_names = audiences
        .iter()
        .all(|audience| audience.as_str().is_some_and(|name| !name.is_empty()));
    all_names
        && audiences
            .iter()
            .any(|audience| audience.as_str() == Some(expected))
}

/// A token that has `roles` must have a `sid`.
fn check_session_binding(claims: &Claims) -> Result<(), AccessTokenRejection> {
    let has_session = claims.get("sid").is_some_and(|sid| !sid.is_null());
    if claims.contains_key("roles") && !has_session {
        return Err(rejected());
    }
    Ok(())
}

/// `sub`, else `client_id`: the first that is a non-empty string.
fn subject(claims: &Claims) -> Result<String, AccessTokenRejection> {
    ["sub", "client_id"]
        .into_iter()
        .filter_map(|name| claims.get(name).and_then(Value::as_str))
        .find(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(rejected)
}

/// No `sid` is no session; a `sid` that is not a non-empty string is refused.
fn session_id(claims: &Claims) -> Result<Option<String>, AccessTokenRejection> {
    match claims.get("sid") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(sid)) if !sid.is_empty() => Ok(Some(sid.clone())),
        Some(_) => Err(rejected()),
    }
}

/// No `roles` claim means `ROLE_USER`; a present claim must be a non-empty list of non-empty
/// strings, which is returned without duplicates in the order given.
fn roles(claims: &Claims) -> Result<Vec<String>, AccessTokenRejection> {
    let Some(raw) = claims.get("roles") else {
        return Ok(vec![ROLE_USER.to_owned()]);
    };
    let values: Vec<&Value> = match raw {
        Value::Array(list) => list.iter().collect(),
        Value::Object(map) => map.values().collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(rejected());
        }
    };
    if values.is_empty() {
        return Err(rejected());
    }
    let mut roles: Vec<String> = Vec::with_capacity(values.len());
    for value in values {
        let role = value
            .as_str()
            .filter(|role| !role.is_empty())
            .ok_or_else(rejected)?;
        if !roles.iter().any(|known| known == role) {
            roles.push(role.to_owned());
        }
    }
    Ok(roles)
}

/// The `scopes` claim of a service token: the non-empty strings of the list, without duplicates.
/// A claim that is absent or is not a list grants nothing: a scope is never assumed.
fn scopes(claims: &Claims) -> Vec<String> {
    let mut scopes: Vec<String> = Vec::new();
    if let Some(Value::Array(list)) = claims.get("scopes") {
        for scope in list.iter().filter_map(Value::as_str) {
            if !scope.is_empty() && !scopes.iter().any(|known| known == scope) {
                scopes.push(scope.to_owned());
            }
        }
    }
    scopes
}

#[cfg(test)]
mod tests;
