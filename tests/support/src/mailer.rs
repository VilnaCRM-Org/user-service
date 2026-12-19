//! Mailer double.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// A message the double captured: who it went to, which template produced it and the values the
/// template was filled with (a confirmation or reset `token`, a `locale`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedMail {
    /// Recipient address.
    pub to: String,
    /// Key of the template.
    pub template: String,
    /// The values of the template.
    pub variables: BTreeMap<String, String>,
}

/// The mail relay is unavailable: the failure of a double built with [`FakeMailer::failing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the mail relay is unavailable")
    }
}

impl std::error::Error for Unavailable {}

/// Captures every message instead of sending it, so that a step can read a token from it.
#[derive(Debug)]
pub struct FakeMailer {
    sent: Mutex<Vec<CapturedMail>>,
    failing: bool,
}

impl FakeMailer {
    /// A mailer that captures every message.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            failing: false,
        }
    }

    /// A mailer that refuses every message.
    #[must_use]
    pub const fn failing() -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            failing: true,
        }
    }

    /// Captures a message.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] for a failing mailer; nothing is captured then.
    pub fn send(&self, mail: CapturedMail) -> Result<(), Unavailable> {
        if self.failing {
            return Err(Unavailable);
        }
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(mail);
        Ok(())
    }

    /// Every captured message, in the order sent.
    #[must_use]
    pub fn sent(&self) -> Vec<CapturedMail> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The messages sent to `address`, in the order sent.
    #[must_use]
    pub fn sent_to(&self, address: &str) -> Vec<CapturedMail> {
        self.sent()
            .into_iter()
            .filter(|mail| mail.to == address)
            .collect()
    }

    /// The `token` value of the latest message to `address` that has one.
    #[must_use]
    pub fn token_for(&self, address: &str) -> Option<String> {
        self.sent_to(address)
            .into_iter()
            .rev()
            .find_map(|mail| mail.variables.get("token").cloned())
    }
}

impl Default for FakeMailer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
