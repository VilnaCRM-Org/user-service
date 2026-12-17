//! The refresh token of a session and the rule that decides what presenting it means.

use std::time::{Duration, SystemTime};

use super::revocation::RevocationReason;

/// How long a rotated token may still be presented once (the PHP default of 60 seconds).
pub const GRACE_WINDOW: Duration = Duration::from_secs(60);

/// What presenting a refresh token means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationOutcome {
    /// The token was not rotated: rotate it with the guard `mark_rotated_if_active`.
    Rotate,
    /// The token was rotated a moment ago and not reused yet: a second client of the same user
    /// may still hold it, so it is accepted once through the guard `mark_grace_used_if_eligible`.
    GraceReuse,
    /// The token was stolen or replayed: revoke the session and every token of it.
    Theft(RevocationReason),
}

/// A refresh token as stored: only the SHA-256 of the secret is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshToken {
    /// Identifier of the token.
    pub id: String,
    /// The session the token belongs to.
    pub session_id: String,
    /// The owner of the session, copied when the token is written.
    pub user_id: String,
    /// SHA-256 of the secret, 64 lower-case hexadecimal characters.
    pub token_hash: String,
    /// When the token was rotated or superseded.
    pub rotated_at: Option<SystemTime>,
    /// Whether the one reuse inside the grace window was spent.
    pub grace_used: bool,
    /// When the token was revoked.
    pub revoked_at: Option<SystemTime>,
    /// Why the token was revoked.
    pub revoked_reason: Option<RevocationReason>,
    /// When the token ends.
    pub expires_at: SystemTime,
}

impl RefreshToken {
    /// A token that was not used yet.
    #[must_use]
    pub const fn issue(
        id: String,
        session_id: String,
        user_id: String,
        token_hash: String,
        expires_at: SystemTime,
    ) -> Self {
        Self {
            id,
            session_id,
            user_id,
            token_hash,
            rotated_at: None,
            grace_used: false,
            revoked_at: None,
            revoked_reason: None,
            expires_at,
        }
    }

    /// Whether the token was rotated.
    #[must_use]
    pub const fn is_rotated(&self) -> bool {
        self.rotated_at.is_some()
    }

    /// Whether the token was revoked.
    #[must_use]
    pub const fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }

    /// Whether `now` is after the end of the token.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now > self.expires_at
    }

    /// Whether the token was rotated and `now` is not later than `grace` after the rotation.
    #[must_use]
    pub fn is_within_grace_period(&self, now: SystemTime, grace: Duration) -> bool {
        self.rotated_at
            .and_then(|rotated_at| rotated_at.checked_add(grace))
            .is_some_and(|end| now <= end)
    }

    /// Decides what presenting this token at `now` means, given every token of its session.
    ///
    /// The order is the PHP order: a rotated token past its grace window is theft; so is one that a
    /// later rotation of the session superseded; so is a second use of the grace window.
    #[must_use]
    pub fn assess(&self, siblings: &[Self], now: SystemTime, grace: Duration) -> RotationOutcome {
        if !self.is_rotated() {
            return RotationOutcome::Rotate;
        }
        if !self.is_within_grace_period(now, grace) {
            return RotationOutcome::Theft(RevocationReason::GracePeriodExpired);
        }
        if self.has_later_rotation(siblings) {
            return RotationOutcome::Theft(RevocationReason::SupersededRotation);
        }
        if self.grace_used {
            return RotationOutcome::Theft(RevocationReason::DoubleGraceUse);
        }
        RotationOutcome::GraceReuse
    }

    /// Whether another live token of the session was rotated after this one.
    fn has_later_rotation(&self, siblings: &[Self]) -> bool {
        siblings.iter().any(|other| {
            other.id != self.id
                && !other.is_revoked()
                && other
                    .rotated_at
                    .zip(self.rotated_at)
                    .is_some_and(|(theirs, ours)| theirs > ours)
        })
    }
}

#[cfg(test)]
mod tests;
