//! The signer of access tokens.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::json;
use shared_domain::{Clock, UuidGenerator};
use user_domain::access_token::{AccessTokenIssuer, IssueFailed, ROLE_SERVICE, ROLE_USER};

use super::{JwtSettings, KeyError, keys};

/// Signs RS256 tokens with the mounted private key.
pub struct JwtIssuer {
    key: EncodingKey,
    settings: JwtSettings,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
}

impl std::fmt::Debug for JwtIssuer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("JwtIssuer")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl JwtIssuer {
    /// An issuer over the PEM private key `private_pem`.
    ///
    /// # Errors
    ///
    /// Returns [`KeyError::Private`] when the key cannot be read.
    pub fn new(
        private_pem: &[u8],
        settings: JwtSettings,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn UuidGenerator>,
    ) -> Result<Self, KeyError> {
        Ok(Self {
            key: keys::encoding(private_pem)?,
            settings,
            clock,
            ids,
        })
    }

    /// The seconds since the epoch of the clock; a clock before the epoch reads as zero.
    fn issued_at(&self) -> u64 {
        self.clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }
}

impl AccessTokenIssuer for JwtIssuer {
    fn issue(&self, subject: &str, session_id: &str) -> Result<String, IssueFailed> {
        let issued_at = self.issued_at();
        let claims = json!({
            "sub": subject,
            "iss": self.settings.issuer,
            "aud": self.settings.audience,
            "exp": issued_at.saturating_add(self.settings.ttl.as_secs()),
            "iat": issued_at,
            "nbf": issued_at,
            "jti": self.ids.generate().to_string(),
            "sid": session_id,
            "roles": [ROLE_USER],
        });
        jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &self.key)
            .ok()
            .ok_or(IssueFailed)
    }

    fn issue_service(
        &self,
        client_id: &str,
        token_id: &str,
        scopes: &[&str],
        lifetime: Duration,
    ) -> Result<String, IssueFailed> {
        let issued_at = self.issued_at();
        let claims = json!({
            "sub": client_id,
            "iss": self.settings.issuer,
            "aud": self.settings.audience,
            "exp": issued_at.saturating_add(lifetime.as_secs()),
            "iat": issued_at,
            "nbf": issued_at,
            "jti": token_id,
            "sid": token_id,
            "roles": [ROLE_SERVICE],
            "scopes": scopes,
        });
        jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &self.key)
            .ok()
            .ok_or(IssueFailed)
    }
}

#[cfg(test)]
mod tests;
