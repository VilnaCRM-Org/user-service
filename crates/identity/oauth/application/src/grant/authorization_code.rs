//! The `authorization_code` grant: a client redeems the code that the authorization endpoint
//! issued (League's `AuthCodeGrant::respondToAccessTokenRequest`).
//!
//! The code is single use and bound to its client, its redirect URI and, when it had a PKCE
//! challenge, to the verifier. The answer carries an access token for the user of the code and a
//! refresh token.

pub mod payload;
pub mod pkce;

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use oauth_domain::client::Client;
use oauth_domain::grant::Grant;
use oauth_domain::repository::AuthorizationCodeRepository;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use shared_domain::Clock;

use super::GrantHandler;
use crate::token_endpoint::access_token::AccessTokenIssuance;
use crate::token_endpoint::client::ClientAuthenticator;
use crate::token_endpoint::refresh_token_issuance::RefreshTokenIssuance;
use crate::token_endpoint::sealer::{PayloadSealer, Purpose};
use crate::token_endpoint::{OAuthError, TokenError, TokenRequest, TokenResponse};
use oauth_domain::pkce::ChallengeDigest;
use payload::CodePayload;
use pkce::ChallengeMethod;

const CANNOT_VALIDATE: &str = "Cannot validate the provided authorization code";

/// The ports of the grant.
#[derive(Debug, Clone)]
pub struct AuthorizationCodePorts {
    /// Authenticates the client.
    pub clients: Arc<ClientAuthenticator>,
    /// The store of the authorization codes.
    pub codes: Arc<dyn AuthorizationCodeRepository>,
    /// Opens the sealed code.
    pub sealer: Arc<dyn PayloadSealer>,
    /// Issues the access token.
    pub access_tokens: Arc<AccessTokenIssuance>,
    /// Issues the refresh token.
    pub refresh_tokens: Arc<RefreshTokenIssuance>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// The digest of the PKCE challenge.
    pub challenges: Arc<dyn ChallengeDigest>,
}

/// Serves `grant_type=authorization_code`.
#[derive(Debug)]
pub struct AuthorizationCodeGrant {
    ports: AuthorizationCodePorts,
}

impl AuthorizationCodeGrant {
    /// The grant over its ports.
    #[must_use]
    pub const fn new(ports: AuthorizationCodePorts) -> Self {
        Self { ports }
    }

    /// The payload of the sealed `code` of the request.
    fn open(&self, request: &TokenRequest) -> Result<CodePayload, TokenError> {
        let sealed = request
            .trimmed("code")?
            .ok_or_else(|| OAuthError::invalid_request("code"))?;
        let cannot_validate = || OAuthError::invalid_grant(CANNOT_VALIDATE);
        let text = self
            .ports
            .sealer
            .open(Purpose::AuthorizationCode, sealed)
            .map_err(|_failed| cannot_validate())?;
        serde_json::from_str(&text).map_err(|_unreadable| cannot_validate().into())
    }

    /// Checks the payload against the client and the request, and returns the stored code.
    async fn validate(
        &self,
        payload: &CodePayload,
        client: &Client,
        request: &TokenRequest,
    ) -> Result<oauth_domain::code::AuthorizationCode, TokenError> {
        let Some(id) = payload.auth_code_id.as_deref() else {
            return Err(OAuthError::invalid_request_hint("Authorization code malformed").into());
        };
        let now = self
            .ports
            .clock
            .now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .as_ref()
            .map_or_default(Duration::as_secs);
        if now > payload.expire_time {
            return Err(OAuthError::invalid_grant("Authorization code has expired").into());
        }
        let revoked = || OAuthError::invalid_grant("Authorization code has been revoked");
        let code = match TokenId::parse(id) {
            Ok(id) => self.ports.codes.find(&id).await?,
            Err(_malformed) => None,
        };
        let Some(code) = code.filter(|code| !code.revoked) else {
            return Err(revoked().into());
        };
        if payload.client_id != client.id.as_str() {
            return Err(OAuthError::invalid_request_hint(
                "Authorization code was not issued to this client",
            )
            .into());
        }
        check_redirect_uri(payload, request)?;
        Ok(code)
    }
}

/// The redirect URI is required in the request when the authorization request had one, and it
/// has to be that one.
fn check_redirect_uri(payload: &CodePayload, request: &TokenRequest) -> Result<(), TokenError> {
    let given = request.trimmed("redirect_uri")?;
    match (payload.redirect_uri.as_deref(), given) {
        (Some(_), None) => Err(OAuthError::invalid_request("redirect_uri").into()),
        (expected, Some(given)) if expected != Some(given) => {
            Err(OAuthError::invalid_request_hint("Invalid redirect URI").into())
        }
        _ => Ok(()),
    }
}

/// The scopes of the code, as the client may have them: League's `validateScopes` over the
/// payload, then the bundle's `finalizeScopes`.
fn finalize_scopes(payload: &CodePayload, client: &Client) -> Result<Vec<Scope>, OAuthError> {
    let requested = payload
        .scopes
        .iter()
        .map(|name| Scope::parse(name).map_err(|_unknown| OAuthError::invalid_scope(name)))
        .collect::<Result<Vec<_>, _>>()?;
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

/// Checks the verifier of the request against the challenge of the code.
fn check_verifier(
    payload: &CodePayload,
    request: &TokenRequest,
    digest: &dyn ChallengeDigest,
) -> Result<(), TokenError> {
    let verifier = request.trimmed("code_verifier")?;
    let Some(challenge) = payload.code_challenge.as_deref() else {
        return match verifier {
            None => Ok(()),
            Some(_) => Err(OAuthError::invalid_request_hint(
                "code_verifier received when no code_challenge is present",
            )
            .into()),
        };
    };
    let verifier = verifier.ok_or_else(|| OAuthError::invalid_request("code_verifier"))?;
    if !pkce::is_well_formed(verifier) {
        return Err(OAuthError::invalid_request_hint(
            "Code Verifier must follow the specifications of RFC-7636.",
        )
        .into());
    }
    let method = payload
        .code_challenge_method
        .as_deref()
        .and_then(ChallengeMethod::parse)
        .ok_or(TokenError::Unavailable)?;
    if method.verifies(digest, verifier, challenge) {
        Ok(())
    } else {
        Err(OAuthError::invalid_grant("Failed to verify `code_verifier`.").into())
    }
}

#[async_trait::async_trait]
impl GrantHandler for AuthorizationCodeGrant {
    fn grant(&self) -> Grant {
        Grant::AuthorizationCode
    }

    async fn respond(&self, request: &TokenRequest) -> Result<TokenResponse, TokenError> {
        let client = self
            .ports
            .clients
            .authenticate(request, Grant::AuthorizationCode, false)
            .await?;
        let payload = self.open(request)?;
        let mut code = self.validate(&payload, &client, request).await?;
        let scopes = finalize_scopes(&payload, &client)?;
        check_verifier(&payload, request, self.ports.challenges.as_ref())?;
        let user = payload.user_id.clone();
        let access = self
            .ports
            .access_tokens
            .issue(&client, user.clone(), scopes.clone())
            .await?;
        let refresh = self
            .ports
            .refresh_tokens
            .issue(&client, &access, user.as_deref(), &scopes)
            .await?;
        code.revoked = true;
        self.ports.codes.save(&code).await?;
        Ok(TokenResponse {
            access_token: access.token,
            expires_in: access.expires_in,
            refresh_token: Some(refresh),
        })
    }
}

#[cfg(test)]
mod tests;
