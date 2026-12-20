//! The password-reset token of an account, and the ports that issue it.
//!
//! The token is `PASSWORD_RESET_TOKEN_LENGTH` random bytes (32 by default) written as hexadecimal
//! digits, mailed once in the clear and kept only as its SHA-256 digest, which is the key of the
//! row. It is valid for `PASSWORD_RESET_TOKEN_EXPIRATION_HOURS` (one hour by default) and, unlike
//! a confirmation token, has no resend backoff: every request of a known address issues a new
//! token, and the tokens issued before stay valid until they are used or expire.
//!
//! A token is single-use: the confirmation of a reset consumes the row atomically (see
//! `user_infrastructure::persistence::password_reset_tokens::consume`), so two concurrent
//! confirmations never both succeed.

pub mod confirmation;
pub mod event;

use std::time::{Duration, SystemTime};

use shared_domain::Uuid;
use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;

pub use confirmation::{
    ConfirmationError, CredentialResetHook, PasswordResetConfirmation, PasswordResetConfirmer,
    ResetTransaction, TokenRefusal, check,
};
pub use event::{PasswordResetConfirmed, PasswordResetEmailSent, PasswordResetRequested};

/// A password-reset token as it is stored: only its digest, never the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordResetToken {
    /// The SHA-256 digest of the token, as 64 lower-case hexadecimal digits.
    pub token_hash: String,
    /// The user the token resets the password of.
    pub user_id: Uuid,
    /// When the token was issued.
    pub created_at: SystemTime,
    /// When the token stops being valid.
    pub expires_at: SystemTime,
    /// Whether the token has been used.
    pub is_used: bool,
}

impl PasswordResetToken {
    /// A token issued at `now` that is valid for `lifetime`.
    #[must_use]
    pub fn issue(token_hash: String, user_id: Uuid, now: SystemTime, lifetime: Duration) -> Self {
        Self {
            token_hash,
            user_id,
            created_at: now,
            expires_at: now.checked_add(lifetime).unwrap_or(now),
            is_used: false,
        }
    }

    /// Whether `now` is past the end of the token; a token is still valid at the very instant it
    /// expires, as in PHP (`$currentTime > $this->expiresAt`).
    #[must_use]
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now > self.expires_at
    }

    /// Marks the token as used.
    pub const fn mark_used(&mut self) {
        self.is_used = true;
    }
}

/// Everything one request of a known address writes in one transaction.
pub struct PasswordResetIssue {
    /// The address the request was made for: the store refuses the issue when the account no
    /// longer has it, so that a request that raced with a change of the address or of the
    /// password mails nobody.
    pub email: String,
    /// The token, as the digest.
    pub token: PasswordResetToken,
    /// The envelopes of the events of the request.
    pub outbox: Vec<OutboxMessage>,
    /// The mails to deliver.
    pub mails: Vec<MailIntent>,
}

impl std::fmt::Debug for PasswordResetIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordResetIssue")
            .field("user_id", &self.token.user_id)
            .finish_non_exhaustive()
    }
}

/// The store of the reset tokens could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the password-reset store is unavailable")]
pub struct PasswordResetStoreError;

/// Stores the tokens of password resets.
#[async_trait::async_trait]
pub trait PasswordResetStore: std::fmt::Debug + Send + Sync {
    /// Inserts the token, the outbox rows and the mail intents in one transaction; nothing is
    /// stored when one of them fails, or when the account is gone or no longer has the address of
    /// the issue.
    ///
    /// # Errors
    ///
    /// [`PasswordResetStoreError`] when the store fails.
    async fn issue(&self, issue: &PasswordResetIssue) -> Result<(), PasswordResetStoreError>;
}

/// What the limiter of the requests of one address decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// The request may go on.
    Allowed,
    /// The address has used up its requests of the interval.
    Limited,
}

/// The limiter of the requests of one address could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the password-reset limiter is unavailable")]
pub struct LimiterUnavailable;

/// Counts the requests of one address, as the `password_reset` limiter of the PHP service did.
#[async_trait::async_trait]
pub trait PasswordResetLimiter: std::fmt::Debug + Send + Sync {
    /// Takes one request of the bucket of the normalised address.
    ///
    /// # Errors
    ///
    /// [`LimiterUnavailable`] when the buckets cannot be reached.
    async fn admit(&self, normalized_email: &str) -> Result<Admission, LimiterUnavailable>;
}

#[cfg(test)]
mod tests;
