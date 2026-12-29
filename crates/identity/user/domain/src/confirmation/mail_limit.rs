//! The daily limits of the confirmation mails, and why a write that sends one failed.
//!
//! Every mail that a client can send to an address of its choice counts: the mail of a sign-up, its
//! resends and the mails of an address change. So they never use up the mails that password resets
//! and security notices need, and nobody can fill the mailbox of somebody else.

use std::time::Duration;

use shared_domain::{Classified, ErrorClass};

use crate::user::UserRepositoryError;

/// What the used-up limit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailLimitScope {
    /// The mails of all clients together.
    Everyone,
    /// The mails to one address.
    Recipient,
    /// The requests of one client.
    Client,
    /// The address changes of one account.
    Account,
}

/// The confirmation mails of the day are used up: nothing was stored and no mail will be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a daily limit of the confirmation mails is used up")]
pub struct SignupMailLimitReached {
    /// The limit that is used up.
    pub scope: MailLimitScope,
    /// The time until the limit allows a mail again: midnight UTC, or the next token of a bucket.
    pub retry_after: Duration,
}

impl SignupMailLimitReached {
    /// The stable, machine-readable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self.scope {
            MailLimitScope::Everyone => "SIGNUP_DAILY_LIMIT_REACHED",
            MailLimitScope::Recipient => "SIGNUP_RECIPIENT_LIMIT_REACHED",
            MailLimitScope::Client => "SIGNUP_CLIENT_LIMIT_REACHED",
            MailLimitScope::Account => "EMAIL_CHANGE_LIMIT_REACHED",
        }
    }

    /// The translation template of the message.
    #[must_use]
    pub const fn translation_template(self) -> &'static str {
        match self.scope {
            MailLimitScope::Everyone => "error.signup-daily-limit-reached",
            MailLimitScope::Recipient => "error.signup-recipient-limit-reached",
            MailLimitScope::Client => "error.signup-client-limit-reached",
            MailLimitScope::Account => "error.email-change-limit-reached",
        }
    }
}

/// A write that also orders a confirmation mail failed; nothing was stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailedWriteError {
    /// The confirmation mails of the day are used up.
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
