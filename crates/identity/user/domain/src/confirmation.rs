//! The e-mail confirmation token of an account, and the registration that stores it.
//!
//! The token is 32 random bytes written as 64 hexadecimal digits, mailed once in the clear and kept
//! only as its SHA-256 digest. It is valid for 24 hours and, like a PHP `ConfirmationToken`, counts
//! its sends: the first mail is the first send, and the next one waits for the backoff of
//! [`RESEND_BACKOFF_MINUTES`].

pub mod mail_limit;
pub mod registration;
pub mod resend;
pub mod store;

use std::time::{Duration, SystemTime};

use shared_domain::Uuid;

pub use mail_limit::{MailLimitScope, MailedWriteError, SignupMailLimitReached};
pub use registration::{Registration, RegistrationStore};
pub use resend::ResendTooSoon;
pub use store::{ConfirmationStore, Consumption, Replacement};

/// How many random bytes a confirmation token has.
pub const TOKEN_BYTES: usize = 32;

/// How long a confirmation token stays valid.
pub const LIFETIME: Duration = Duration::from_hours(24);

/// The minutes to wait after the send number `n` (counted from zero) before the next one; the
/// sends after the table have no wait.
pub const RESEND_BACKOFF_MINUTES: [u64; 6] = [1, 1, 3, 4, 1440, 0];

/// A confirmation token as it is stored: only its digest, never the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmationToken {
    /// The SHA-256 digest of the token, as 64 lower-case hexadecimal digits.
    pub token_hash: String,
    /// The user the token confirms.
    pub user_id: Uuid,
    /// The address the token was issued for; it stops confirming once the address changed.
    pub email: String,
    /// How many times the token was sent.
    pub times_sent: u32,
    /// The earliest moment of the next send.
    pub allowed_to_send_after: SystemTime,
    /// When the token stops being valid.
    pub expires_at: SystemTime,
}

impl ConfirmationToken {
    /// A token whose first mail goes out at `now`: one send counted and the wait of the first
    /// backoff step.
    #[must_use]
    pub fn issue(token_hash: String, user_id: Uuid, email: String, now: SystemTime) -> Self {
        Self {
            token_hash,
            user_id,
            email,
            times_sent: 1,
            allowed_to_send_after: after(now, backoff(0)),
            expires_at: after(now, LIFETIME),
        }
    }

    /// Whether the token has expired at `now`.
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expires_at <= now
    }

    /// Whether the token can still confirm the account whose address is `email`: it has not
    /// expired and was issued for that address.
    #[must_use]
    pub fn confirms(&self, email: &str, now: SystemTime) -> bool {
        !self.is_expired(now) && self.email == email
    }

    /// The token of a resend at `now`, whose digest is `token_hash`, for the account `user_id`
    /// with the address `email`; `previous` is the token the user has now.
    ///
    /// # Errors
    ///
    /// [`ResendTooSoon`] when `previous` is still valid and its wait has not passed.
    pub fn resend(
        previous: Option<&Self>,
        token_hash: String,
        user_id: Uuid,
        email: String,
        now: SystemTime,
    ) -> Result<Self, ResendTooSoon> {
        let Some(previous) = previous.filter(|token| !token.is_expired(now)) else {
            return Ok(Self::issue(token_hash, user_id, email, now));
        };
        if now <= previous.allowed_to_send_after {
            return Err(ResendTooSoon {
                retry_at: previous.allowed_to_send_after,
            });
        }
        let index = usize::try_from(previous.times_sent).unwrap_or(usize::MAX);
        Ok(Self {
            token_hash,
            user_id,
            email,
            times_sent: previous.times_sent.saturating_add(1),
            allowed_to_send_after: after(now, backoff(index)),
            expires_at: after(now, LIFETIME),
        })
    }
}

/// The wait that follows the send number `index`, counted from zero.
#[must_use]
pub fn backoff(index: usize) -> Duration {
    let minutes = RESEND_BACKOFF_MINUTES.get(index).copied().unwrap_or(0);
    Duration::from_mins(minutes)
}

fn after(time: SystemTime, span: Duration) -> SystemTime {
    time.checked_add(span).unwrap_or(time)
}

#[cfg(test)]
mod tests;
