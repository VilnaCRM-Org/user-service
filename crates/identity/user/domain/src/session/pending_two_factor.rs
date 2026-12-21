//! The state between a correct password and a correct second factor.

use std::time::{Duration, SystemTime};

/// How long a pending second-factor step lasts (the PHP default of five minutes).
pub const PENDING_TWO_FACTOR_TTL: Duration = Duration::from_mins(5);

/// How many wrong codes end the step.
pub const MAX_FAILED_ATTEMPTS: u32 = 5;

/// A sign-in that waits for its second factor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTwoFactor {
    /// Identifier of the step (the `pending_session_id` of the sign-in answer).
    pub id: String,
    /// The user who signs in.
    pub user_id: String,
    /// When the step began.
    pub created_at: SystemTime,
    /// When the step ends.
    pub expires_at: SystemTime,
    /// Whether the user asked to stay signed in.
    pub remember_me: bool,
    /// How many wrong codes were presented.
    pub failed_attempts: u32,
}

impl PendingTwoFactor {
    /// A step that begins at `created_at` and lasts [`PENDING_TWO_FACTOR_TTL`].
    #[must_use]
    pub fn begin(id: String, user_id: String, created_at: SystemTime) -> Self {
        Self {
            id,
            user_id,
            created_at,
            expires_at: created_at
                .checked_add(PENDING_TWO_FACTOR_TTL)
                .unwrap_or(created_at),
            remember_me: false,
            failed_attempts: 0,
        }
    }

    /// The same step, for a user who asked to stay signed in.
    #[must_use]
    pub const fn with_remember_me(mut self) -> Self {
        self.remember_me = true;
        self
    }

    /// Counts a wrong code.
    pub const fn record_failed_attempt(&mut self) {
        self.failed_attempts = self.failed_attempts.saturating_add(1);
    }

    /// Whether so many wrong codes were presented that the step ends.
    #[must_use]
    pub const fn has_exhausted_attempts(&self) -> bool {
        self.failed_attempts >= MAX_FAILED_ATTEMPTS
    }

    /// Whether `now` is after the end of the step.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now > self.expires_at
    }
}

#[cfg(test)]
mod tests;
