//! The scopes of a token request: the ones asked for (the default one when none is named),
//! checked against the scopes the server knows and the scopes the client may ask for.

use oauth_domain::client::Client;
use oauth_domain::scope::Scope;

use super::error::OAuthError;
use super::request::TokenRequest;

/// The scopes `request` asks for, as `client` may have them.
///
/// The `scope` parameter is a space-separated list; when it is absent the default scopes of the
/// server are asked for. A client without a list of scopes may have any known scope; a client
/// with one may have only those.
///
/// # Errors
///
/// Returns `invalid_scope` for an unknown scope or one the client may not have, and
/// `invalid_request` for a `scope` that is no text.
pub fn resolve(request: &TokenRequest, client: &Client) -> Result<Vec<Scope>, OAuthError> {
    let requested = match request.trimmed("scope")? {
        Some(text) => parse(text)?,
        None => Scope::DEFAULT.to_vec(),
    };
    if client.scopes.is_empty() {
        return Ok(requested);
    }
    let denied = requested
        .iter()
        .copied()
        .find(|scope| !client.permits_scope(*scope));
    denied.map_or_else(
        || Ok(requested),
        |scope| Err(OAuthError::invalid_scope(scope.as_str())),
    )
}

/// The scopes that `client` has for the `requested` ones (the bundle's `finalizeScopes`).
///
/// A client without a list of scopes has what was requested, a request that names none gets the
/// scopes of the client, and a scope that the client may not have is refused.
///
/// # Errors
///
/// Returns `invalid_scope` for the first requested scope that the client may not have.
pub fn finalize(requested: Vec<Scope>, client: &Client) -> Result<Vec<Scope>, OAuthError> {
    if client.scopes.is_empty() {
        return Ok(requested);
    }
    if requested.is_empty() {
        return Ok(client.scopes.clone());
    }
    let refused = requested
        .iter()
        .find(|scope| !client.permits_scope(**scope))
        .copied();
    refused.map_or(Ok(requested), |scope| {
        Err(OAuthError::invalid_scope(scope.as_str()))
    })
}

/// The scopes of a space-separated list, each known to the server; blank items are skipped.
///
/// # Errors
///
/// Returns `invalid_scope` for the first name that is no scope of the server.
pub fn parse(text: &str) -> Result<Vec<Scope>, OAuthError> {
    text.trim()
        .split(' ')
        .filter(|name| !name.is_empty())
        .map(|name| Scope::parse(name).map_err(|_unknown| OAuthError::invalid_scope(name)))
        .collect()
}

#[cfg(test)]
mod tests;
