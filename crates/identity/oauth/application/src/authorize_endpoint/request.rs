//! The authorization request, read and validated.
//!
//! League's `AuthCodeGrant` does it (`canRespondToAuthorizationRequest` and `validateAuthorizationRequest`), in the same order, so
//! that a request with several faults gets the error League gives it.

use oauth_domain::client::Client;
use oauth_domain::scope::Scope;

use super::redirect::make_redirect_uri;
use super::redirect_uri::is_registered;
use crate::grant::authorization_code::pkce::{self, ChallengeMethod};
use crate::token_endpoint::request::Parameter;
use crate::token_endpoint::{OAuthError, TokenRequest};

/// The PKCE challenge of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    /// The challenge, as RFC 7636 writes it.
    pub value: String,
    /// How it was derived from the verifier.
    pub method: ChallengeMethod,
}

/// A request that passed the validation of League.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationRequest {
    /// The client that asks.
    pub client: Client,
    /// The scopes it asks for (the default ones when it names none).
    pub scopes: Vec<Scope>,
    /// The `redirect_uri` of the request; `None` when the client has exactly one registered.
    pub redirect_uri: Option<String>,
    /// The URI the answer goes to: the one of the request, else the only one of the client.
    pub answer_uri: String,
    /// The `state`, which the answer returns.
    pub state: Option<String>,
    /// The PKCE challenge, which a public client must send.
    pub challenge: Option<Challenge>,
}

/// Whether the authorization code grant answers the request: `response_type` is exactly `code`
/// and a `client_id` is present (an empty one counts, as PHP's `isset` counts it).
#[must_use]
pub fn is_code_request(query: &TokenRequest) -> bool {
    matches!(
        query.parameter("response_type"),
        Some(Parameter::Text(text)) if text == "code"
    ) && query.parameter("client_id").is_some()
}

/// The `client_id` of the request.
///
/// # Errors
///
/// Returns `invalid_request` when it is blank or no text.
pub fn client_id(query: &TokenRequest) -> Result<&str, OAuthError> {
    query
        .trimmed("client_id")?
        .ok_or_else(|| OAuthError::invalid_request("client_id"))
}

/// Validates the request of `client`: the redirect URI, the state, the scopes and the PKCE
/// challenge.
///
/// # Errors
///
/// Returns the error of the first rule that fails. An unregistered redirect URI is
/// `invalid_client`; an unknown scope is `invalid_scope` answered as a redirect; the rest are
/// `invalid_request`.
pub fn validate(query: &TokenRequest, client: Client) -> Result<AuthorizationRequest, OAuthError> {
    let redirect_uri = query.trimmed("redirect_uri")?.map(str::to_owned);
    let base = match (&redirect_uri, client.redirect_uris.as_slice()) {
        (Some(uri), registered) if is_registered(uri, registered) => uri.clone(),
        (None, [only]) => only.as_str().to_owned(),
        _ => return Err(OAuthError::invalid_client()),
    };
    let state = query.trimmed("state")?.map(str::to_owned);
    let scopes = scopes(
        query,
        &make_redirect_uri(&base, &[("state", state.as_deref())]),
    )?;
    let challenge = challenge(query, &client)?;
    Ok(AuthorizationRequest {
        client,
        scopes,
        redirect_uri,
        answer_uri: base,
        state,
        challenge,
    })
}

/// The scopes of the request; an unknown one is answered to `redirect`.
fn scopes(query: &TokenRequest, redirect: &str) -> Result<Vec<Scope>, OAuthError> {
    let default = Scope::DEFAULT.map(Scope::as_str).join(" ");
    let text = query.trimmed("scope")?.unwrap_or(&default);
    text.trim()
        .split(' ')
        .filter(|name| !name.is_empty())
        .map(|name| {
            Scope::parse(name).map_err(|_unknown| {
                OAuthError::invalid_scope(name).with_redirect(redirect.to_owned())
            })
        })
        .collect()
}

/// The challenge of the request. A public client has to send one; a client that sends none and is
/// confidential goes without.
fn challenge(query: &TokenRequest, client: &Client) -> Result<Option<Challenge>, OAuthError> {
    let Some(value) = query.trimmed("code_challenge")? else {
        return if client.is_confidential() {
            Ok(None)
        } else {
            Err(OAuthError::invalid_request_hint(
                "Code challenge must be provided for public clients",
            ))
        };
    };
    let name = query.trimmed("code_challenge_method")?.unwrap_or("plain");
    let method = ChallengeMethod::parse(name).ok_or_else(|| {
        let methods: Vec<String> = ChallengeMethod::ALL
            .iter()
            .map(|method| format!("`{}`", method.as_str()))
            .collect();
        OAuthError::invalid_request_hint(&format!(
            "Code challenge method must be one of {}",
            methods.join(", ")
        ))
    })?;
    if !pkce::is_well_formed(value) {
        return Err(OAuthError::invalid_request_hint(
            "Code challenge must follow the specifications of RFC-7636.",
        ));
    }
    Ok(Some(Challenge {
        value: value.to_owned(),
        method,
    }))
}

#[cfg(test)]
mod tests;
