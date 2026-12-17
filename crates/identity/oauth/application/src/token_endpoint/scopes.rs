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
/// with one may have only those, and gets all of them when the request names none.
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
    if requested.is_empty() {
        return Ok(client.scopes.clone());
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

fn parse(text: &str) -> Result<Vec<Scope>, OAuthError> {
    text.trim()
        .split(' ')
        .filter(|name| !name.is_empty())
        .map(|name| Scope::parse(name).map_err(|_unknown| OAuthError::invalid_scope(name)))
        .collect()
}

#[cfg(test)]
mod tests;
