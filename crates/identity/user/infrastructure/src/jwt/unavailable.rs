//! The adapters of a service whose key files cannot be read.
//!
//! The service still starts, so that liveness answers and readiness reports the unreadable key
//! (story 2.13); until the keys are readable it issues no token and accepts none.

use std::time::Duration;

use user_domain::access_token::{
    AccessTokenIssuer, AccessTokenRejection, AccessTokenVerifier, IssueFailed, Principal,
};

/// Accepts no token.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableVerifier;

impl AccessTokenVerifier for UnavailableVerifier {
    fn verify(&self, _token: &str) -> Result<Principal, AccessTokenRejection> {
        Err(AccessTokenRejection::Invalid)
    }
}

/// Issues no token.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableIssuer;

impl AccessTokenIssuer for UnavailableIssuer {
    fn issue(&self, _subject: &str, _session_id: &str) -> Result<String, IssueFailed> {
        Err(IssueFailed)
    }

    fn issue_service(
        &self,
        _client_id: &str,
        _token_id: &str,
        _scopes: &[&str],
        _lifetime: Duration,
    ) -> Result<String, IssueFailed> {
        Err(IssueFailed)
    }
}

#[cfg(test)]
mod tests;
