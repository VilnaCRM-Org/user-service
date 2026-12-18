//! The `jsonb` lists of the tables as text, and back into the types of the model.

use oauth_domain::client::RedirectUri;
use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use serde_json::Value;

/// The JSON array of `items`.
pub(super) fn encode<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    Value::from_iter(items).to_string()
}

/// The strings of a stored JSON array; NULL and `null` are an empty list.
fn decode(text: Option<&str>) -> Result<Vec<String>, sqlx::Error> {
    let list = text
        .map(serde_json::from_str::<Option<Vec<String>>>)
        .transpose()
        .map_err(super::stored_invalid)?;
    Ok(list.flatten().unwrap_or_default())
}

/// The JSON array of the grant names.
pub(super) fn encode_grants(grants: &[Grant]) -> String {
    encode(grants.iter().map(|grant| grant.as_str()))
}

/// The JSON array of the scope names.
pub(super) fn encode_scopes(scopes: &[Scope]) -> String {
    encode(scopes.iter().map(|scope| scope.as_str()))
}

/// The JSON array of the redirect URIs.
pub(super) fn encode_redirect_uris(uris: &[RedirectUri]) -> String {
    encode(uris.iter().map(RedirectUri::as_str))
}

/// The entries of `stored` that `parse` still knows.
///
/// An empty list of grants or scopes means "everything is allowed", so a stored list whose every
/// entry is gone must not decode to an empty one: a client restricted to a retired grant would
/// become a client that may use all of them. It is an error, and the client cannot be used.
fn known<T, E>(
    stored: &[String],
    parse: impl Fn(&str) -> Result<T, E>,
) -> Result<Vec<T>, sqlx::Error> {
    let kept: Vec<T> = stored.iter().filter_map(|name| parse(name).ok()).collect();
    if kept.is_empty() && !stored.is_empty() {
        return Err(sqlx::Error::Decode(
            "every entry of the stored list is unknown".into(),
        ));
    }
    Ok(kept)
}

/// The grants of a stored list, without the names that are not served any more.
///
/// # Errors
///
/// A non-empty list in which no name is served any more is an error, as is invalid JSON.
pub(super) fn decode_grants(text: Option<&str>) -> Result<Vec<Grant>, sqlx::Error> {
    known(&decode(text)?, Grant::parse)
}

/// The scopes of a stored list, without the names that are not known any more.
///
/// # Errors
///
/// A non-empty list in which no name is known any more is an error, as is invalid JSON.
pub(super) fn decode_scopes(text: Option<&str>) -> Result<Vec<Scope>, sqlx::Error> {
    known(&decode(text)?, Scope::parse)
}

/// The redirect URIs of a stored list, without the texts that are not usable any more.
pub(super) fn decode_redirect_uris(text: Option<&str>) -> Result<Vec<RedirectUri>, sqlx::Error> {
    Ok(decode(text)?
        .iter()
        .filter_map(|uri| RedirectUri::parse(uri).ok())
        .collect())
}

#[cfg(test)]
mod tests;
