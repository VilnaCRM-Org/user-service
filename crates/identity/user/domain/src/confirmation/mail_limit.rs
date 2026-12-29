//! The daily limit of the confirmation mails, and why a write that sends one failed.
//!
//! Every mail that a visitor can cause without an account (the mail of a sign-up and its resends)
//! counts, so that they never use up the mails that password resets and security notices need.

use std::time::Duration;

use shared_domain::{Classified, ErrorClass};

use crate::user::UserRepositoryError;

/// The sign-up mails of the day are used up: nothing was stored and no mail will be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the sign-up mails of the day are used up")]
pub struct SignupMailLimitReached {
    /// The time until the next day of the count begins, at midnight UTC.
    pub retry_after: Duration,
}

impl SignupMailLimitReached {
    /// The stable, machine-readable code.
    pub const CODE: &'static str = "SIGNUP_DAILY_LIMIT_REACHED";

    /// The translation template of the message.
    pub const TRANSLATION_TEMPLATE: &'static str = "error.signup-daily-limit-reached";
}

/// A write that also orders a confirmation mail failed; nothing was stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailedWriteError {
    /// The sign-up mails of the day are used up.
    #[error(transparent)]
    Limit(#[from] SignupMailLimitReached),
    /// The store refused the account or could not answer.
    #[error(transparent)]
    Store(#[from] UserRepositoryError),
}

impl Classified for MailedWriteError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Limit(_) => ErrorClass::Transient,
            Self::Store(error) => error.class(),
        }
    }
}

#[cfg(test)]
mod tests;
