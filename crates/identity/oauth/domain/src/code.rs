//! Authorization codes.

use std::time::{Duration, SystemTime};

use crate::client::ClientId;
use crate::scope::Scope;
use crate::token::TokenId;

/// How long an authorization code is valid (`AUTH_CODE_TTL=PT10M`).
pub const AUTH_CODE_TTL: Duration = Duration::from_mins(10);

/// An authorization code that the authorization endpoint issued and the token endpoint redeems once.
///
/// It has the shape of an access token: the same identifier form, user, scopes and client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationCode {
    /// The identifier.
    pub id: TokenId,
    /// When the code stops being valid.
    pub expiry: SystemTime,
    /// The user that authorised the client: the e-mail of the user.
    pub user_identifier: Option<String>,
    /// Whether the code was revoked (or already redeemed).
    pub revoked: bool,
    /// The scopes the user granted.
    pub scopes: Vec<Scope>,
    /// The client the code was issued to. No foreign key: a removed client leaves its codes.
    pub client: ClientId,
}

impl AuthorizationCode {
    /// A code that is not revoked.
    #[must_use]
    pub const fn new(
        id: TokenId,
        expiry: SystemTime,
        client: ClientId,
        user_identifier: Option<String>,
        scopes: Vec<Scope>,
    ) -> Self {
        Self {
            id,
            expiry,
            user_identifier,
            revoked: false,
            scopes,
            client,
        }
    }

    /// Whether the code is no longer valid at `now`.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expiry <= now
    }
}

#[cfg(test)]
mod tests;
