//! RS256 access tokens with the claims of the PHP service.
//!
//! The issuer signs, the verifier checks the signature and then applies the claim rules of the PHP
//! `AccessTokenValidator`: expiry, issuer, audience, session binding, subject and roles.

mod claims;
#[cfg(test)]
mod fixtures;
mod issuer;
mod keys;
mod unavailable;
mod verifier;

use std::time::Duration;

pub use issuer::JwtIssuer;
pub use keys::KeyError;
pub use unavailable::{UnavailableIssuer, UnavailableVerifier};
pub use verifier::JwtVerifier;

/// What every token of the service says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtSettings {
    /// The `iss` claim that tokens carry and must carry.
    pub issuer: String,
    /// The `aud` claim that tokens carry and must carry.
    pub audience: String,
    /// The lifetime of a token: `exp` is `iat` plus this many seconds.
    pub ttl: Duration,
}
