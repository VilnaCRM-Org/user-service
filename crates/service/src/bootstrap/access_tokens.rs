//! The access-token issuer and verifier of the service, built from the mounted key files.

use std::sync::Arc;

use shared_domain::{Clock, UuidGenerator};
use user_domain::access_token::{AccessTokenIssuer, AccessTokenVerifier};
use user_infrastructure::jwt::{
    JwtIssuer, JwtSettings, JwtVerifier, UnavailableIssuer, UnavailableVerifier,
};

use crate::config::Config;

/// The two ports over the key files of `config`.
///
/// A key that cannot be read is logged and replaced by an adapter that issues and accepts
/// nothing, so that the service starts and readiness reports the key.
pub(super) fn access_tokens(
    config: &Config,
    clock: &Arc<dyn Clock>,
    ids: &Arc<dyn UuidGenerator>,
) -> (Arc<dyn AccessTokenIssuer>, Arc<dyn AccessTokenVerifier>) {
    let settings = JwtSettings {
        issuer: config.auth.jwt_issuer.clone(),
        audience: config.auth.jwt_audience.clone(),
        ttl: config.auth.access_token_ttl,
    };
    (
        issuer(config, &settings, clock, ids),
        verifier(config, settings, clock),
    )
}

fn issuer(
    config: &Config,
    settings: &JwtSettings,
    clock: &Arc<dyn Clock>,
    ids: &Arc<dyn UuidGenerator>,
) -> Arc<dyn AccessTokenIssuer> {
    let issuer = read(&config.auth.jwt_private_key_file).and_then(|pem| {
        JwtIssuer::new(&pem, settings.clone(), Arc::clone(clock), Arc::clone(ids))
            .inspect_err(|error| tracing::error!(%error, "the JWT private key is unusable"))
            .ok()
    });
    match issuer {
        Some(issuer) => Arc::new(issuer),
        None => Arc::new(UnavailableIssuer),
    }
}

fn verifier(
    config: &Config,
    settings: JwtSettings,
    clock: &Arc<dyn Clock>,
) -> Arc<dyn AccessTokenVerifier> {
    let verifier = read(&config.auth.jwt_public_key_file).and_then(|pem| {
        JwtVerifier::new(&pem, settings, Arc::clone(clock))
            .inspect_err(|error| tracing::error!(%error, "the JWT public key is unusable"))
            .ok()
    });
    match verifier {
        Some(verifier) => Arc::new(verifier),
        None => Arc::new(UnavailableVerifier),
    }
}

/// The bytes of the key file, or `None` after logging why not.
fn read(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path)
        .inspect_err(|error| tracing::error!(path, %error, "a JWT key file cannot be read"))
        .ok()
}

#[cfg(test)]
mod tests;
