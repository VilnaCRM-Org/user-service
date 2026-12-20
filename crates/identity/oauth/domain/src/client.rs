//! The client registry: the applications that may ask the authorization server for tokens.

use crate::grant::Grant;
use crate::scope::Scope;
use crate::secret::ClientSecretHash;

/// The longest client identifier (`varchar(32)` of the table and of the PHP mapping).
pub const MAX_CLIENT_ID_LENGTH: usize = 32;

/// The text is not a client identifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a client identifier")]
pub struct InvalidClientId {
    /// The rejected text.
    pub value: String,
}

/// The identifier of a client: 1 to 32 ASCII letters, digits, `-`, `_` or `.`.
///
/// League generates 32 hexadecimal characters; the Behat scenarios use readable names such as
/// `ClientCredId`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClientId(String);

impl ClientId {
    /// Checks that `value` has the identifier form.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidClientId`] for any other text.
    pub fn parse(value: &str) -> Result<Self, InvalidClientId> {
        let is_id = !value.is_empty()
            && value.len() <= MAX_CLIENT_ID_LENGTH
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        if is_id {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidClientId {
                value: value.to_owned(),
            })
        }
    }

    /// The identifier text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ClientId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The text is not a redirect URI.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a redirect URI")]
pub struct InvalidRedirectUri {
    /// The rejected text.
    pub value: String,
}

/// A redirect URI that a client registered: a non-empty text without whitespace or control
/// characters. It is compared as a whole, so no normalisation happens here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RedirectUri(String);

impl RedirectUri {
    /// Checks that `value` can be a registered URI.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRedirectUri`] for an empty text and for one with whitespace or a control
    /// character.
    pub fn parse(value: &str) -> Result<Self, InvalidRedirectUri> {
        let is_uri =
            !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control());
        if is_uri {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidRedirectUri {
                value: value.to_owned(),
            })
        }
    }

    /// The URI text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An OAuth client.
///
/// An empty list of grants allows no grant (League allowed every one; an operator now lists the
/// grants of a client), an empty list of scopes allows every scope, and a client with no redirect
/// URI matches none. A client with no secret is public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// The identifier.
    pub id: ClientId,
    /// The display name.
    pub name: String,
    /// The digest of the secret; `None` for a public client.
    pub secret: Option<ClientSecretHash>,
    /// The registered redirect URIs.
    pub redirect_uris: Vec<RedirectUri>,
    /// The grants the client may use; empty means none.
    pub grants: Vec<Grant>,
    /// The scopes the client may ask for; empty means all.
    pub scopes: Vec<Scope>,
    /// Whether the client may be used at all.
    pub active: bool,
    /// Whether the `plain` PKCE method is allowed besides `S256`.
    pub allow_plain_text_pkce: bool,
}

impl Client {
    /// A new active client with no redirect URI, grant or scope restriction and `S256` only.
    #[must_use]
    pub const fn new(id: ClientId, name: String, secret: Option<ClientSecretHash>) -> Self {
        Self {
            id,
            name,
            secret,
            redirect_uris: Vec::new(),
            grants: Vec::new(),
            scopes: Vec::new(),
            active: true,
            allow_plain_text_pkce: false,
        }
    }

    /// The client with the redirect URIs `uris`.
    #[must_use]
    pub fn with_redirect_uris(mut self, uris: Vec<RedirectUri>) -> Self {
        self.redirect_uris = uris;
        self
    }

    /// The client restricted to `grants`.
    #[must_use]
    pub fn with_grants(mut self, grants: Vec<Grant>) -> Self {
        self.grants = grants;
        self
    }

    /// The client restricted to `scopes`.
    #[must_use]
    pub fn with_scopes(mut self, scopes: Vec<Scope>) -> Self {
        self.scopes = scopes;
        self
    }

    /// Whether the client holds a secret.
    #[must_use]
    pub const fn is_confidential(&self) -> bool {
        self.secret.is_some()
    }

    /// Whether the client may use `grant`.
    #[must_use]
    pub fn supports_grant(&self, grant: Grant) -> bool {
        self.grants.contains(&grant)
    }

    /// Whether the client may ask for `scope`.
    #[must_use]
    pub fn permits_scope(&self, scope: Scope) -> bool {
        self.scopes.is_empty() || self.scopes.contains(&scope)
    }

    /// Whether `uri` is one of the registered redirect URIs.
    #[must_use]
    pub fn has_redirect_uri(&self, uri: &str) -> bool {
        self.redirect_uris.iter().any(|known| known.as_str() == uri)
    }
}

#[cfg(test)]
mod tests;
