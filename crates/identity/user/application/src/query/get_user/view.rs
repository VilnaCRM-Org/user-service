//! The read model of a user, as every read operation shows it.

use user_domain::access_token::Principal;
use user_domain::user::{AvatarKey, User};

use super::access::owns;

/// Where the avatars are served from: the configured public origin, then the key prefix of the
/// object store, then the key (`ConfiguredAvatarUrlResolver`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarUrls {
    base: String,
    prefix: String,
}

impl AvatarUrls {
    /// The resolver of `public_base_url`; `key_prefix` is the prefix inside the object store that
    /// is part of the URL path, empty for the local driver. Slashes at the ends are ignored.
    #[must_use]
    pub fn new(public_base_url: &str, key_prefix: &str) -> Self {
        let prefix = key_prefix.trim_matches('/');
        Self {
            base: public_base_url.trim_end_matches('/').to_owned(),
            prefix: if prefix.is_empty() {
                String::new()
            } else {
                format!("{prefix}/")
            },
        }
    }

    /// The public URL of the avatar `key`.
    #[must_use]
    pub fn url(&self, key: &AvatarKey) -> String {
        format!("{}/{}{}", self.base, self.prefix, key.as_str())
    }
}

/// A user as a client reads it: the `output` group of the PHP serializer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserView {
    /// The identifier.
    pub id: String,
    /// The e-mail address.
    pub email: String,
    /// The initials.
    pub initials: String,
    /// Whether the address is confirmed.
    pub confirmed: bool,
    /// Whether the account has a password; an unknown state reads as true.
    pub has_password: bool,
    /// The address that awaits confirmation.
    pub pending_email: Option<String>,
    /// Whether two-factor authentication is on; `None` for everybody but the owner.
    pub two_factor_enabled: Option<bool>,
    /// The public URL of the avatar.
    pub avatar_url: Option<String>,
}

impl UserView {
    /// The view of `user` for `viewer`: `twoFactorEnabled` is shown to the owner only.
    #[must_use]
    pub fn of(user: &User, viewer: Option<&Principal>, avatars: &AvatarUrls) -> Self {
        Self {
            id: user.id().to_string(),
            email: user.email().to_owned(),
            initials: user.initials().to_owned(),
            confirmed: user.is_confirmed(),
            has_password: user.has_password(),
            pending_email: user.pending_email().map(ToOwned::to_owned),
            two_factor_enabled: owns(viewer, user).then(|| user.is_two_factor_enabled()),
            avatar_url: user.avatar_key().map(|key| avatars.url(key)),
        }
    }
}

#[cfg(test)]
mod tests;
