//! Stops the service when an application key is not the one that the database was used with.
//!
//! A regenerated key breaks what was made with the old one: every access token, the subjects of
//! the OAuth tokens, the authorization codes and refresh tokens, and the second factor of every
//! account. The database remembers a fingerprint of each key, so a key that was lost and
//! generated again stops the first process that starts with it, and the canary of the release
//! with it, instead of locking the users out. A planned rotation names the keys that may change in
//! `ACCEPTED_KEY_CHANGES`.

use std::time::Duration;

use sha2::{Digest as _, Sha256};
use shared_infrastructure::persistence::key_fingerprints::{KeyStanding, PgKeyFingerprints};
use sqlx::PgPool;

use crate::config::Config;
use crate::config::auth::{
    AuthSettings, KEY_JWT, KEY_OAUTH, KEY_OAUTH_ENCRYPTION, KEY_TWO_FACTOR_ENCRYPTION,
};
use crate::config::rules::hexadecimal;

/// The pause between two attempts to read the fingerprints.
const ATTEMPT_INTERVAL: Duration = Duration::from_secs(5);

/// A key is not the one that the database was used with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "the key `{0}` is not the one that this database was used with; restore the sealed key, or accept a planned rotation with ACCEPTED_KEY_CHANGES={0}"
)]
pub struct KeyChanged(pub &'static str);

/// A key by its name, with its fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    name: &'static str,
    fingerprint: String,
    accepted: bool,
}

fn log_accepted(name: &str) {
    tracing::warn!(key = name, "accepted the change of a key");
}

fn log_unreadable(error: &sqlx::Error) {
    tracing::warn!(%error, "the fingerprints of the keys could not be compared");
}

fn log_unreachable(error: &sqlx::Error) {
    tracing::debug!(%error, "the fingerprints of the keys could not be compared");
}

/// Logs that the fingerprints could not be read, and says whether the warning was given. An answer
/// of the database, such as a missing table, is a warning, once; readiness reports the rest.
fn report(error: &sqlx::Error, reported: bool) -> bool {
    let warn = !reported && error.as_database_error().is_some();
    if warn {
        log_unreadable(error);
    } else {
        log_unreachable(error);
    }
    reported || warn
}

/// Compares the keys of the process with the ones that the database was used with.
#[derive(Debug)]
pub struct KeyGuard {
    store: PgKeyFingerprints,
    keys: Vec<Key>,
    interval: Duration,
}

impl KeyGuard {
    /// The guard of the keys of `config` over the database behind `pool`.
    #[must_use]
    pub fn new(pool: PgPool, config: &Config) -> Self {
        Self {
            store: PgKeyFingerprints::new(pool),
            keys: keys(&config.auth),
            interval: ATTEMPT_INTERVAL,
        }
    }

    /// Waits this long between two attempts to read the fingerprints.
    #[must_use]
    pub const fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Completes only when a key has changed, with that key. An unreachable database is tried
    /// again: readiness reports it, and it must not stop the service.
    pub async fn changed(self) -> KeyChanged {
        let mut reported = false;
        loop {
            match self.settle().await {
                Ok(None) => return std::future::pending().await,
                Ok(Some(changed)) => return changed,
                Err(error) => reported = report(&error, reported),
            }
            tokio::time::sleep(self.interval).await;
        }
    }

    /// The first key that has changed, after every key was compared or recorded.
    async fn settle(&self) -> Result<Option<KeyChanged>, sqlx::Error> {
        let mut changed = None;
        for key in &self.keys {
            let standing = self
                .store
                .settle(key.name, &key.fingerprint, key.accepted)
                .await?;
            match standing {
                KeyStanding::Known => {}
                KeyStanding::Replaced => log_accepted(key.name),
                KeyStanding::Changed => changed = changed.or(Some(KeyChanged(key.name))),
            }
        }
        Ok(changed)
    }
}

/// The keys that are there; a missing one is left to readiness and to the rules of production.
fn keys(auth: &AuthSettings) -> Vec<Key> {
    // The white space around a PEM text means nothing; a secret is used byte for byte, so it is compared like that.
    let file = |path: &str| {
        let text = std::fs::read(path).unwrap_or_default();
        text.trim_ascii().to_vec()
    };
    let secret = |value: &str| value.as_bytes().to_vec();
    [
        (KEY_JWT, file(&auth.jwt_public_key_file)),
        (KEY_OAUTH, file(&auth.oauth_private_key_file)),
        (
            KEY_OAUTH_ENCRYPTION,
            secret(auth.oauth_encryption_key.expose()),
        ),
        (
            KEY_TWO_FACTOR_ENCRYPTION,
            secret(auth.two_factor_encryption_key.expose()),
        ),
    ]
    .into_iter()
    .filter(|(_, material)| !material.is_empty())
    .map(|(name, material)| Key {
        name,
        fingerprint: separated(name, &material),
        accepted: auth.accepted_key_changes.iter().any(|key| key == name),
    })
    .collect()
}

/// The fingerprint of `material` as the key `name`: the name separates it from every other use of
/// the same bytes.
fn separated(name: &str, material: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"user-service/key-fingerprint/v1\0");
    hasher.update(name.as_bytes());
    hasher.update(b"\0");
    hasher.update(material);
    hexadecimal(&hasher.finalize())
}

#[cfg(test)]
mod tests;
