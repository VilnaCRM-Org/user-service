//! The rules of a resend: who may be sent a new mail and when, as the PHP `ConfirmationToken`
//! kept them.
//!
//! A resend replaces the token of the user by a new one that keeps the count of sends and the wait
//! of the old one. It is refused while the wait of the last send has not passed. A token that
//! expired is as good as none, as the expired Redis key of the PHP service was, so the resend
//! after it starts again at the first step of the backoff.

use std::time::SystemTime;

/// The resend came before the wait of the last send ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a new confirmation mail may be sent after the wait of the last one")]
pub struct ResendTooSoon {
    /// The earliest moment of the next send.
    pub retry_at: SystemTime,
}

impl ResendTooSoon {
    /// The stable, machine-readable code of the refusal.
    pub const CODE: &'static str = "CONFIRMATION_RESEND_TOO_SOON";

    /// The translation template of the refusal.
    pub const TRANSLATION_TEMPLATE: &'static str = "error.user-timed-out";
}

#[cfg(test)]
mod tests;
