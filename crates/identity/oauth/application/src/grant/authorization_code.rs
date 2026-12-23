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
use oauth_domain::repository::{AuthorizationCodeRepository, CredentialsRevoker};
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use shared_domain::Clock;

use super::GrantHandler;
use crate::authorize_endpoint::owner::{Account, OwnerDirectory};
use crate::token_endpoint::access_token::AccessTokenIssuance;
use crate::token_endpoint::client::ClientAuthenticator;
use crate::token_endpoint::refresh_token_issuance::{Holder, RefreshTokenIssuance};
use crate::token_endpoint::scopes;
use crate::token_endpoint::sealer::{PayloadSealer, Purpose};
use crate::token_endpoint::{OAuthError, TokenError, TokenRequest, TokenResponse};
use oauth_domain::pkce::ChallengeDigest;
use payload::CodePayload;
use pkce::ChallengeMethod;

const REVOKED: &str = "Authorization code has been revoked";
const CANNOT_VALIDATE: &str = "Cannot validate the provided authorization code";

/// The ports of the grant.
#[derive(Debug, Clone)]
pub struct AuthorizationCodePorts {
    /// Authenticates the client.
    pub clients: Arc<ClientAuthenticator>,
    /// The store of the authorization codes.
    pub codes: Arc<dyn AuthorizationCodeRepository>,
    /// Revokes the tokens issued from a code that is redeemed a second time.
    pub credentials: Arc<dyn CredentialsRevoker>,
    /// The accounts of the users of the codes.
    pub owners: Arc<dyn OwnerDirectory>,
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
        let revoked = || OAuthError::invalid_grant(REVOKED);
        let code = match TokenId::parse(id) {
            Ok(id) => self.ports.codes.find(&id).await?,
            Err(_malformed) => None,
        };
        let Some(code) = code else {
            return Err(revoked().into());
        };
        if code.revoked {
            return Err(self.refuse_revoked(&code, client, payload).await);
        }
        if payload.client_id != client.id.as_str() {
            return Err(OAuthError::invalid_request_hint(
                "Authorization code was not issued to this client",
            )
            .into());
        }
        check_redirect_uri(payload, request)?;
        Ok(code)
    }

    /// The refusal of a code that was revoked: when the client is the one the code was issued to,
    /// it is a second redemption and what was issued from the code is revoked first.
    async fn refuse_revoked(
        &self,
        code: &oauth_domain::code::AuthorizationCode,
        client: &Client,
        payload: &CodePayload,
    ) -> TokenError {
        if payload.client_id == client.id.as_str()
            && let Err(failed) = self.revoke_issued(&code.id).await
        {
            return failed;
        }
        OAuthError::invalid_grant(REVOKED).into()
    }

    /// Revokes what was issued from the code: when a redeemed code comes back (RFC 6749 section
    /// 4.1.2, RFC 9700 section 4.5), and when the account of the code changed while the code was
    /// redeemed. The client was authenticated and the code is its own, so the request cannot revoke
    /// the tokens of another client.
    async fn revoke_issued(&self, code: &TokenId) -> Result<(), TokenError> {
        self.ports
            .credentials
            .revoke_for_authorization_code(code)
            .await?;
        Ok(())
    }

    /// The account that holds the address of the code, before anything of the code is validated:
    /// a change of the credentials that commits from here on is told apart by what the account
    /// says afterwards, and one that committed before is seen by the reads that follow.
    async fn account_of(&self, payload: &CodePayload) -> Result<Option<Account>, TokenError> {
        let Some(user) = payload.user_id.as_deref() else {
            return Ok(None);
        };
        self.ports
            .owners
            .account(user)
            .await
            .map_err(|_unavailable| TokenError::Unavailable)
    }

    /// The tokens are stored: a change of the account that has not committed yet revoked what
    /// existed then and does not see them, so the account is asked for with a read that waits for
    /// the change. When it is not the one read before, they are revoked and the request refused.
    async fn confirm_owner_settled(
        &self,
        user: Option<&str>,
        before: Option<&Account>,
        code: &TokenId,
        (access, refresh): (&TokenId, &TokenId),
    ) -> Result<(), TokenError> {
        let Some(user) = user else {
            return Ok(());
        };
        let Ok(settled) = self.ports.owners.settled_account(user).await else {
            // Nothing of the pair reaches the client, so none of it stays usable if it can be
            // helped; the failure of the check is the answer either way. The pair is revoked by
            // its own identifiers, which needs no search over the code.
            let _best_effort = self.ports.refresh_tokens.withdraw(refresh).await;
            let _best_effort = self.ports.access_tokens.withdraw(access).await;
            return Err(TokenError::Unavailable);
        };
        if settled.as_ref() == before {
            return Ok(());
        }
        self.revoke_issued(code).await?;
        Err(OAuthError::invalid_grant(REVOKED).into())
    }

    /// The tokens are stored: when a second redemption ran since the code was claimed, it revoked
    /// what existed then, so what this request stored is revoked now and the request is refused.
    async fn confirm_unreplayed(&self, code: &TokenId) -> Result<(), TokenError> {
        if self
            .ports
            .credentials
            .authorization_code_replayed(code)
            .await?
        {
            self.revoke_issued(code).await?;
            return Err(OAuthError::invalid_grant(REVOKED).into());
        }
        Ok(())
    }
}

/// The code of a user is good only while the account it was issued for holds the address and has
/// not had its credentials ended since.
fn check_owner(payload: &CodePayload, account: Option<&Account>) -> Result<(), TokenError> {
    if payload.user_id.is_none() {
        return Ok(());
    }
    let revoked = || TokenError::from(OAuthError::invalid_grant(REVOKED));
    let account = account.ok_or_else(revoked)?;
    let same_account = payload
        .account_id
        .as_ref()
        .is_none_or(|id| *id == account.id);
    let same_epoch = payload
        .credentials_epoch
        .is_none_or(|epoch| epoch == account.credentials_epoch);
    if same_account && same_epoch {
        Ok(())
    } else {
        Err(revoked())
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
    scopes::finalize(requested, client)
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
        let account = self.account_of(&payload).await?;
        let code = self.validate(&payload, &client, request).await?;
        let scopes = finalize_scopes(&payload, &client)?;
        check_verifier(&payload, request, self.ports.challenges.as_ref())?;
        check_owner(&payload, account.as_ref())?;
        // The code is claimed before anything is issued: of two requests that redeem it at the
        // same time only one wins, and the other is refused as a revoked code.
        if !self.ports.codes.revoke(&code.id).await? {
            self.revoke_issued(&code.id).await?;
            return Err(OAuthError::invalid_grant(REVOKED).into());
        }
        let user = payload.user_id.clone();
        let access = self
            .ports
            .access_tokens
            .issue(&client, user.clone(), scopes.clone())
            .await?;
        let refresh = self
            .ports
            .refresh_tokens
            .issue(
                &client,
                &access,
                Holder {
                    user: user.as_deref(),
                    account: account.as_ref().map(|account| account.id.as_str()),
                    scopes: &scopes,
                    code: Some(&code.id),
                },
            )
            .await?;
        let pair = (&access.id, &refresh.id);
        self.confirm_owner_settled(user.as_deref(), account.as_ref(), &code.id, pair)
            .await?;
        self.confirm_unreplayed(&code.id).await?;
        Ok(TokenResponse {
            access_token: access.token,
            expires_in: access.expires_in,
            refresh_token: Some(refresh.sealed),
        })
    }
}

#[cfg(test)]
mod tests;
