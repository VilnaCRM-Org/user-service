//! The grant handlers of the token endpoint, one per grant type.
//!
//! A handler authenticates the client its own way and issues the tokens of its grant; the
//! endpoint only finds it by the `grant_type` of the request.

pub mod authorization_code;
pub mod client_credentials;
pub mod refresh_token;

use std::fmt::Debug;

use oauth_domain::grant::Grant;

use crate::token_endpoint::{TokenError, TokenRequest, TokenResponse};

/// Answers the token requests of one grant type.
#[async_trait::async_trait]
pub trait GrantHandler: Debug + Send + Sync {
    /// The grant this handler serves.
    fn grant(&self) -> Grant;

    /// The tokens for `request`, whose `grant_type` names [`GrantHandler::grant`].
    ///
    /// # Errors
    ///
    /// Returns the RFC 6749 error of the request, or [`TokenError::Unavailable`].
    async fn respond(&self, request: &TokenRequest) -> Result<TokenResponse, TokenError>;
}
