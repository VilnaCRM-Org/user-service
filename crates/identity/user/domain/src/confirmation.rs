//! The e-mail confirmation token of an account, and the registration that stores it.
//!
//! The token is 32 random bytes written as 64 hexadecimal digits, mailed once in the clear and kept
//! only as its SHA-256 digest. It is valid for 24 hours and, like a PHP `ConfirmationToken`, counts
//! its sends: the first mail is the first send, and the next one waits for the backoff of
//! [`RESEND_BACKOFF_MINUTES`].

pub mod registration;

use std::time::{Duration, SystemTime};

use shared_domain::Uuid;

pub use registration::{Registration, RegistrationStore};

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
