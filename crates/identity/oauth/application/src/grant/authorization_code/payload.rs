//! The payload of an authorization code, in the keys and the order of League's `AuthCodeGrant`.
//!
//! It is what the sealed `code` stands for, and it carries everything the redemption checks: the
//! client, the redirect URI of the request, the PKCE challenge and the expiry.

use serde::{Deserialize, Serialize};

/// What a sealed authorization code holds.
///
/// Every field has a default, so that a payload with a missing key is read as such and refused by
/// the checks of the grant instead of failing to parse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodePayload {
    /// The client the code was issued to.
    #[serde(default)]
    pub client_id: String,
    /// The redirect URI of the authorization request, when it had one.
    #[serde(default)]
    pub redirect_uri: Option<String>,
    /// The identifier of the stored code.
    #[serde(default)]
    pub auth_code_id: Option<String>,
    /// The names of the scopes that were granted.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// The user that authorised the client (the e-mail).
    #[serde(default)]
    pub user_id: Option<String>,
    /// The second at which the code expires.
    #[serde(default)]
    pub expire_time: u64,
    /// The PKCE challenge of the request.
    #[serde(default)]
    pub code_challenge: Option<String>,
    /// The method of the challenge.
    #[serde(default)]
    pub code_challenge_method: Option<String>,
}

#[cfg(test)]
mod tests;
