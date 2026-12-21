//! The port that turns the payload of an authorization code or of a refresh token into the opaque
//! text the client holds (League's `CryptTrait`, keyed by `OAUTH_ENCRYPTION_KEY`).

use std::fmt::Debug;

/// What a sealed text stands for; it is bound into the sealing, so a refresh token cannot be
/// redeemed as an authorization code or the other way round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The `code` of the authorization endpoint.
    AuthorizationCode,
    /// The `refresh_token` of the token endpoint.
    RefreshToken,
}

impl Purpose {
    /// The label that is bound into the sealing.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AuthorizationCode => "oauth-authorization-code",
            Self::RefreshToken => "oauth-refresh-token",
        }
    }
}

/// The payload could not be sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the payload could not be sealed")]
pub struct SealFailed;

/// The text is not a payload sealed for this purpose with this key: it is malformed, altered, or
/// sealed with another key or for another purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the sealed text cannot be opened")]
pub struct OpenFailed;

/// Seals and opens payloads; the composition root implements it with an authenticated cipher.
pub trait PayloadSealer: Debug + Send + Sync {
    /// The opaque text that stands for `payload`.
    ///
    /// # Errors
    ///
    /// Returns [`SealFailed`] when the payload cannot be sealed.
    fn seal(&self, purpose: Purpose, payload: &str) -> Result<String, SealFailed>;

    /// The payload that `sealed` stands for.
    ///
    /// # Errors
    ///
    /// Returns [`OpenFailed`] for any text that [`PayloadSealer::seal`] did not produce for
    /// `purpose` with the same key.
    fn open(&self, purpose: Purpose, sealed: &str) -> Result<String, OpenFailed>;
}

#[cfg(test)]
mod tests;
