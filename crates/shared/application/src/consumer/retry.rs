//! How many times a message is attempted and when it goes to the dead-letter topic.

use std::time::Duration;

use super::handler::HandlerError;

/// The attempts of a message and the wait before each retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Handling attempts of one message, the first one included.
    pub max_attempts: u32,
    /// The wait before a message that came back through the retry topic is handled again.
    pub delay: Duration,
}

/// What to do with a message whose handler failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Publish it to the retry topic; `attempts` handling attempts have failed so far.
    Retry {
        /// Failed attempts so far, this one included.
        attempts: u32,
    },
    /// Publish it to the dead-letter topic after `attempts` failed attempts.
    DeadLetter {
        /// Failed attempts, this one included.
        attempts: u32,
    },
}

impl RetryPolicy {
    /// The verdict for a failure of `error` on a message that had failed `failed` times before.
    #[must_use]
    pub const fn decide(&self, failed: u32, error: &HandlerError) -> Verdict {
        let attempts = failed.saturating_add(1);
        if matches!(error, HandlerError::Transient(_)) && attempts < self.max_attempts {
            Verdict::Retry { attempts }
        } else {
            Verdict::DeadLetter { attempts }
        }
    }
}

#[cfg(test)]
mod tests;
