//! Access tokens and refresh tokens.

use std::time::{Duration, SystemTime};

use shared_domain::Uuid;

use crate::client::ClientId;
use crate::scope::Scope;

/// The longest token identifier (`varchar(80)`: League's 80 hexadecimal characters).
pub const MAX_TOKEN_ID_LENGTH: usize = 80;

/// How long an access token is valid (`ACCESS_TOKEN_TTL=PT1H`).
pub const ACCESS_TOKEN_TTL: Duration = Duration::from_hours(1);

/// How long a refresh token is valid (`REFRESH_TOKEN_TTL=P1M`).
///
/// PHP adds one calendar month; the domain has no calendar, so a month is 30 days here. The
/// application layer of the token endpoint may compute the exact month and pass it as the expiry.
pub const REFRESH_TOKEN_TTL: Duration = Duration::from_hours(24 * 30);

/// The text is not a token identifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a token identifier")]
pub struct InvalidTokenId {
    /// The rejected text.
    pub value: String,
}

/// The identifier of an access token, an authorization code or a refresh token: 1 to 80 ASCII
/// letters, digits, `-`, `_` or `.`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TokenId(String);

impl TokenId {
    /// Checks that `value` has the identifier form.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidTokenId`] for any other text.
    pub fn parse(value: &str) -> Result<Self, InvalidTokenId> {
        let is_id = !value.is_empty()
            && value.len() <= MAX_TOKEN_ID_LENGTH
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        if is_id {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidTokenId {
                value: value.to_owned(),
            })
        }
    }

    /// An identifier of 64 hexadecimal characters from two generated UUIDs. A UUID has no
    /// character that the identifier form refuses, so there is no failure to handle.
    #[must_use]
    pub fn from_uuids(first: Uuid, second: Uuid) -> Self {
        Self(format!(
            "{}{}",
            first.as_uuid().simple(),
            second.as_uuid().simple()
        ))
    }

    /// The identifier text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for TokenId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// An access token that the server issued.
///
/// The user is named by `user_identifier`, which is the e-mail of the user, as in the PHP model;
/// a token of the `client_credentials` grant has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessToken {
    /// The identifier (the `jti` of the JWT).
    pub id: TokenId,
    /// When the token stops being valid.
    pub expiry: SystemTime,
    /// The user the token acts for.
    pub user_identifier: Option<String>,
    /// Whether the token was revoked.
    pub revoked: bool,
    /// The scopes the token carries.
    pub scopes: Vec<Scope>,
    /// The client the token was issued to. No foreign key: a removed client leaves its tokens.
    pub client: ClientId,
}

impl AccessToken {
    /// A token that is not revoked.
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

    /// Whether the token is no longer valid at `now`.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expiry <= now
    }
}

/// A refresh token that the server issued.
///
/// The link to the access token is cleared when that token is removed, so the record also names
/// its client and its user itself: a revocation reaches the refresh tokens of a user or a client
/// whether or not their access tokens are still stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshToken {
    /// The identifier.
    pub id: TokenId,
    /// When the token stops being valid.
    pub expiry: SystemTime,
    /// Whether the token was revoked (or already used).
    pub revoked: bool,
    /// The access token it was issued with; `None` once that token was cleared.
    pub access_token: Option<TokenId>,
    /// The client the token was issued to; `None` for a record that predates the column.
    pub client: Option<ClientId>,
    /// The user the token acts for (the e-mail), if any.
    pub user_identifier: Option<String>,
    /// The authorization code the token, or the token it was rotated from, was issued from; a
    /// second redemption of the code revokes every token that carries its identifier.
    pub authorization_code: Option<TokenId>,
}

impl RefreshToken {
    /// A token that is not revoked.
    #[must_use]
    pub const fn new(id: TokenId, expiry: SystemTime, access_token: Option<TokenId>) -> Self {
        Self {
            id,
            expiry,
            revoked: false,
            access_token,
            client: None,
            user_identifier: None,
            authorization_code: None,
        }
    }

    /// The token issued from the authorization code `code`.
    #[must_use]
    pub fn with_authorization_code(mut self, code: Option<TokenId>) -> Self {
        self.authorization_code = code;
        self
    }

    /// The token issued to `client` for `user_identifier`.
    #[must_use]
    pub fn with_owner(mut self, client: ClientId, user_identifier: Option<String>) -> Self {
        self.client = Some(client);
        self.user_identifier = user_identifier;
        self
    }

    /// Whether the token is no longer valid at `now`.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expiry <= now
    }
}

#[cfg(test)]
mod tests;
