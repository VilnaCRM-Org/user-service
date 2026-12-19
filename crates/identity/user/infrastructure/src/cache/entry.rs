//! The JSON form of a cached user.

use serde::{Deserialize, Serialize};
use shared_domain::Uuid;
use user_domain::user::{AvatarKey, User, UserRecord};

/// The stored state of a user as the cache keeps it.
#[derive(Debug, Serialize, Deserialize)]
pub struct CachedUser {
    id: String,
    email: String,
    initials: String,
    password_hash: String,
    confirmed: bool,
    two_factor_enabled: bool,
    two_factor_secret: Option<String>,
    last_accepted_totp_timestep: Option<i64>,
    has_password: Option<bool>,
    pending_email: Option<String>,
    avatar_key: Option<String>,
}

impl CachedUser {
    /// The JSON text of `user`; empty when it cannot be written, which [`CachedUser::decode`] reads
    /// as an entry that is not one.
    #[must_use]
    pub fn encode(user: &User) -> String {
        serde_json::to_string(&Self::of(user.record())).unwrap_or_default()
    }

    /// The user of a JSON text; `None` when the text is not what [`CachedUser::encode`] writes.
    #[must_use]
    pub fn decode(text: &str) -> Option<User> {
        serde_json::from_str::<Self>(text)
            .ok()
            .and_then(Self::into_user)
    }

    fn of(record: &UserRecord) -> Self {
        Self {
            id: record.id.to_string(),
            email: record.email.clone(),
            initials: record.initials.clone(),
            password_hash: record.password_hash.clone(),
            confirmed: record.confirmed,
            two_factor_enabled: record.two_factor_enabled,
            two_factor_secret: record.two_factor_secret.clone(),
            last_accepted_totp_timestep: record.last_accepted_totp_timestep,
            has_password: record.has_password,
            pending_email: record.pending_email.clone(),
            avatar_key: record.avatar_key.as_ref().map(ToString::to_string),
        }
    }

    fn into_user(self) -> Option<User> {
        let avatar_key = match self.avatar_key {
            Some(key) => Some(AvatarKey::parse(&key).ok()?),
            None => None,
        };
        Some(User::restore(UserRecord {
            id: Uuid::parse(&self.id).ok()?,
            email: self.email,
            initials: self.initials,
            password_hash: self.password_hash,
            confirmed: self.confirmed,
            two_factor_enabled: self.two_factor_enabled,
            two_factor_secret: self.two_factor_secret,
            last_accepted_totp_timestep: self.last_accepted_totp_timestep,
            has_password: self.has_password,
            pending_email: self.pending_email,
            avatar_key,
        }))
    }
}

#[cfg(test)]
mod tests;
