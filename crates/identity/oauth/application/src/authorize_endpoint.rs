//! The authorization endpoint of `GET /api/oauth/authorize` (League's `AuthorizationController`
//! and `AuthCodeGrant::validateAuthorizationRequest` and `completeAuthorizationRequest`).
//!
//! The request is validated as League validates it; the signed-in resource owner then consents
//! (or not), and the client is redirected with a sealed authorization code, or with
//! `access_denied`. The code is stored for ten minutes (`AUTH_CODE_TTL`) and redeemed once by the
//! [`authorization_code`](crate::grant::authorization_code) grant.

pub mod consent;
pub mod owner;
pub mod redirect;
pub mod redirect_uri;
pub mod request;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oauth_domain::client::{Client, ClientId};
use oauth_domain::code::AuthorizationCode;
use oauth_domain::grant::Grant;
use oauth_domain::repository::{AuthorizationCodeRepository, ClientRepository};
use oauth_domain::token::TokenId;
use shared_domain::{Clock, UuidGenerator};

use crate::grant::authorization_code::payload::CodePayload;
use crate::grant::authorization_code::pkce::ChallengeMethod;
use crate::token_endpoint::sealer::{PayloadSealer, Purpose};
use crate::token_endpoint::{OAuthError, TokenError, TokenRequest};
use consent::{AuthorizationConsent, Consent, ConsentRequest};
use owner::ResourceOwner;
use redirect::make_redirect_uri;
use request::AuthorizationRequest;

/// The hint of the redirect that refuses a request.
const DENIED_HINT: &str = "The user denied the request";

/// The ports of the authorization endpoint.
#[derive(Debug, Clone)]
pub struct AuthorizePorts {
    /// The client registry.
    pub clients: Arc<dyn ClientRepository>,
    /// The store of the authorization codes.
    pub codes: Arc<dyn AuthorizationCodeRepository>,
    /// Seals the payload of a code.
    pub sealer: Arc<dyn PayloadSealer>,
    /// Decides whether the resource owner grants the access.
    pub consent: Arc<dyn AuthorizationConsent>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Answers the authorization requests of signed-in users.
#[derive(Debug)]
pub struct AuthorizeEndpoint {
    ports: AuthorizePorts,
    code_lifetime: Duration,
}

impl AuthorizeEndpoint {
    /// An endpoint over `ports` that issues codes valid for `code_lifetime` (`AUTH_CODE_TTL`).
    #[must_use]
    pub const fn new(ports: AuthorizePorts, code_lifetime: Duration) -> Self {
        Self {
            ports,
            code_lifetime,
        }
    }

    /// The URI to redirect the browser to for the request `query` of `owner`: the redirect URI
    /// of the client with a code, once the owner consented.
    ///
    /// # Errors
    ///
    /// Returns the RFC 6749 error of the request (for `access_denied`, and `invalid_scope`, the
    /// error carries the redirect it is answered with), or [`TokenError::Unavailable`] when the
    /// registry, the store or the sealer fails.
    pub async fn authorize(
        &self,
        query: &TokenRequest,
        owner: &ResourceOwner,
    ) -> Result<String, TokenError> {
        if !request::is_code_request(query) {
            return Err(OAuthError::unsupported_grant_type().into());
        }
        let client = self.client(request::client_id(query)?).await?;
        let request = request::validate(query, client)?;
        ensure_pkce_allowed(&request)?;
        let decision = self
            .ports
            .consent
            .decide(&ConsentRequest {
                owner,
                client: &request.client,
                scopes: &request.scopes,
            })
            .await;
        let state = request.state.as_deref();
        let base = request.answer_uri.as_str();
        match decision {
            Consent::Approved => {
                let code = self.issue(&request, owner).await?;
                Ok(make_redirect_uri(
                    base,
                    &[("code", Some(&code)), ("state", state)],
                ))
            }
            Consent::Denied => Err(OAuthError::access_denied(
                DENIED_HINT,
                make_redirect_uri(base, &[("state", state)]),
            )
            .into()),
        }
    }

    /// The client `id`; one that does not exist, is inactive or may not use the authorization code
    /// grant is `invalid_client`, which is never redirected to the client (RFC 6749 section
    /// 4.1.2.1): the token endpoint refuses such a client in the same way.
    async fn client(&self, id: &str) -> Result<Client, TokenError> {
        let Ok(id) = ClientId::parse(id) else {
            return Err(OAuthError::invalid_client().into());
        };
        self.ports
            .clients
            .find(&id)
            .await?
            .filter(|client| client.active && client.supports_grant(Grant::AuthorizationCode))
            .ok_or_else(|| OAuthError::invalid_client().into())
    }

    /// Stores the code of `request` and returns the sealed text that stands for it.
    async fn issue(
        &self,
        request: &AuthorizationRequest,
        owner: &ResourceOwner,
    ) -> Result<String, TokenError> {
        let expiry = self
            .ports
            .clock
            .now()
            .checked_add(self.code_lifetime)
            .ok_or(TokenError::Unavailable)?;
        let id = TokenId::from_uuids(self.ports.ids.generate(), self.ports.ids.generate());
        let scopes = request.scopes.clone();
        self.ports
            .codes
            .save(&AuthorizationCode::new(
                id.clone(),
                expiry,
                request.client.id.clone(),
                Some(owner.identifier().to_owned()),
                scopes,
            ))
            .await?;
        let payload = Self::payload(request, owner, &id, expiry)?;
        let text = serde_json::to_string(&payload)
            .ok()
            .ok_or(TokenError::Unavailable)?;
        self.ports
            .sealer
            .seal(Purpose::AuthorizationCode, &text)
            .ok()
            .ok_or(TokenError::Unavailable)
    }

    /// What the sealed code says: the request, its owner and when the code ends.
    fn payload(
        request: &AuthorizationRequest,
        owner: &ResourceOwner,
        id: &TokenId,
        expiry: SystemTime,
    ) -> Result<CodePayload, TokenError> {
        Ok(CodePayload {
            client_id: request.client.id.to_string(),
            redirect_uri: request.redirect_uri.clone(),
            auth_code_id: Some(id.to_string()),
            scopes: request
                .scopes
                .iter()
                .map(|scope| scope.as_str().to_owned())
                .collect(),
            user_id: Some(owner.identifier().to_owned()),
            account_id: owner.account().map(|account| account.id.clone()),
            credentials_epoch: owner.account().map(|account| account.credentials_epoch),
            expire_time: expiry
                .duration_since(UNIX_EPOCH)
                .ok()
                .ok_or(TokenError::Unavailable)?
                .as_secs(),
            code_challenge: request
                .challenge
                .as_ref()
                .map(|challenge| challenge.value.clone()),
            code_challenge_method: request
                .challenge
                .as_ref()
                .map(|challenge| challenge.method.as_str().to_owned()),
        })
    }
}

/// The `plain` method is for the clients that are registered to use it (the bundle's check after
/// the validation of League).
fn ensure_pkce_allowed(request: &AuthorizationRequest) -> Result<(), OAuthError> {
    let plain = request
        .challenge
        .as_ref()
        .is_some_and(|challenge| challenge.method == ChallengeMethod::Plain);
    if plain && !request.client.allow_plain_text_pkce {
        return Err(OAuthError::invalid_request_hint(
            "Plain code challenge method is not allowed for this client",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
