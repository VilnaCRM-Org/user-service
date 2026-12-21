//! Access tokens: the claims every token carries, the principal a verified token stands for and
//! the ports that issue and verify tokens.
//!
//! The signature scheme and the encoding belong to the infrastructure layer; this module fixes
//! what the application and the HTTP layer may ask for and what they get back.

pub mod principal;

use std::fmt::Debug;
use std::time::Duration;

pub use principal::{Principal, ROLE_SERVICE, ROLE_USER, SCOPE_USERS_CREATE};

/// The message of a token that is not a well-formed, correctly signed RS256 token.
pub const MESSAGE_INVALID_TOKEN: &str = "Invalid access token.";

/// The message of a signed token whose claims are not acceptable.
pub const MESSAGE_INVALID_CLAIMS: &str = "Invalid access token claims.";

/// Why a presented token is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AccessTokenRejection {
    /// The token is malformed, uses another algorithm or carries a signature that does not match.
    #[error("Invalid access token.")]
    Invalid,
    /// The token is signed, but a claim is missing, malformed, expired, not yet valid or names
    /// another issuer or audience.
    #[error("Invalid access token claims.")]
    InvalidClaims,
}

/// A token could not be signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the access token could not be signed")]
pub struct IssueFailed;

/// Signs access tokens for a session.
pub trait AccessTokenIssuer: Debug + Send + Sync {
    /// A token for `subject` bound to the session `session_id`, valid from now for the configured
    /// lifetime and carrying the role [`ROLE_USER`].
    ///
    /// # Errors
    ///
    /// Returns [`IssueFailed`] when the token cannot be signed.
    fn issue(&self, subject: &str, session_id: &str) -> Result<String, IssueFailed>;

    /// A token of the OAuth server for the client `client_id`: it carries the role
    /// [`ROLE_SERVICE`], the `scopes` it was granted and the identifier `token_id` as `jti` and
    /// `sid`, and it is valid from now for `lifetime`.
    ///
    /// # Errors
    ///
    /// Returns [`IssueFailed`] when the token cannot be signed.
    fn issue_service(
        &self,
        client_id: &str,
        token_id: &str,
        scopes: &[&str],
        lifetime: Duration,
    ) -> Result<String, IssueFailed>;
}

/// Verifies presented access tokens.
pub trait AccessTokenVerifier: Debug + Send + Sync {
    /// The principal that `token` stands for.
    ///
    /// # Errors
    ///
    /// Returns [`AccessTokenRejection`] when the token is not accepted.
    fn verify(&self, token: &str) -> Result<Principal, AccessTokenRejection>;
}

#[cfg(test)]
mod tests;
