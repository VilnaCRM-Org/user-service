//! The sign-in session that an access token refers to.

use std::time::SystemTime;

use super::revocation::RevocationReason;

/// The client a session was opened from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientContext {
    /// The address of the client.
    pub ip_address: String,
    /// The user agent of the client.
    pub user_agent: String,
}

/// A session of a user on one client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Identifier of the session (the `sid` claim of its access tokens).
    pub id: String,
    /// Identifier of the owner.
    pub user_id: String,
    /// The address the session was opened from.
    pub ip_address: String,
    /// The user agent the session was opened with.
    pub user_agent: String,
    /// When the session was opened.
    pub created_at: SystemTime,
    /// When the session ends.
    pub expires_at: SystemTime,
    /// When the session was revoked.
    pub revoked_at: Option<SystemTime>,
    /// Why the session was revoked.
    pub revoked_reason: Option<RevocationReason>,
    /// Whether the user asked to stay signed in.
    pub remember_me: bool,
}

impl Session {
    /// A session that is neither revoked nor expired; `lifetime` is its start and its end.
    #[must_use]
    pub fn open(
        id: String,
        user_id: String,
        client: ClientContext,
        lifetime: (SystemTime, SystemTime),
        remember_me: bool,
    ) -> Self {
        let (created_at, expires_at) = lifetime;
        Self {
            id,
            user_id,
            ip_address: client.ip_address,
            user_agent: client.user_agent,
            created_at,
            expires_at,
            revoked_at: None,
            revoked_reason: None,
            remember_me,
        }
    }

    /// Whether the session was revoked.
    #[must_use]
    pub const fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }

    /// Whether `now` is after the end of the session.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now > self.expires_at
    }

    /// Whether the session is neither revoked nor expired.
    #[must_use]
    pub fn is_active(&self, now: SystemTime) -> bool {
        !self.is_revoked() && !self.is_expired(now)
    }

    /// Revokes the session; a revoked session keeps its first time and reason.
    pub const fn revoke(&mut self, at: SystemTime, reason: RevocationReason) {
        if self.revoked_at.is_none() {
            self.revoked_at = Some(at);
            self.revoked_reason = Some(reason);
        }
    }
}

#[cfg(test)]
mod tests;
