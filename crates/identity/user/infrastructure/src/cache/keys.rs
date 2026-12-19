//! The keys and the lifetimes of the user cache, as the PHP `CacheKeyBuilder` and the policy of the
//! cached repository fixed them.

use std::time::Duration;

use shared_domain::Uuid;
use user_domain::credential::TokenHash as _;

use crate::crypto::Sha256TokenHash;

/// How long a user stays cached under its identifier.
pub const BY_ID_TTL: Duration = Duration::from_secs(600);

/// How long a user stays cached under its address.
pub const BY_EMAIL_TTL: Duration = Duration::from_secs(300);

/// The key of the user with identifier `id`: `user.<id>`.
#[must_use]
pub fn id_key(id: Uuid) -> String {
    format!("user.{id}")
}

/// The key of the user with address `email`: `user.email.<sha256>`, where the digest is taken over
/// the address in ASCII lower case (the PHP `strtolower`).
#[must_use]
pub fn email_key(email: &str) -> String {
    format!(
        "user.email.{}",
        Sha256TokenHash::new().digest(&email.to_ascii_lowercase())
    )
}

#[cfg(test)]
mod tests;
