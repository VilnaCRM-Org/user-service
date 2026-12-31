//! Cancels an e-mail change (`CancelEmailChangeCommandHandler`), for the mutation
//! `cancelEmailChangeUser`.
//!
//! The call is public: whoever holds the cancellation token that was mailed to the old address may
//! withdraw the change. The confirmation token cannot cancel.

use shared_domain::{Command, CommandHandler, Locale};
use user_domain::email_change::RequestKind;

use super::email_change::EmailChangeTokenError;
use super::email_change::settle::EmailChangeSettler;

/// Cancels the e-mail change of the cancellation token `token`.
#[derive(Clone, PartialEq, Eq)]
pub struct CancelEmailChange {
    /// The token of the mail to the old address.
    pub token: String,
}

impl std::fmt::Debug for CancelEmailChange {
    /// Leaves the token out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CancelEmailChange")
            .finish_non_exhaustive()
    }
}

impl Command for CancelEmailChange {
    type Error = EmailChangeTokenError;
    const NAME: &'static str = "CancelEmailChange";
}

/// Handles [`CancelEmailChange`].
#[derive(Debug, Clone)]
pub struct CancelEmailChangeHandler {
    settler: EmailChangeSettler,
}

impl CancelEmailChangeHandler {
    /// The handler over `settler`.
    #[must_use]
    pub const fn new(settler: EmailChangeSettler) -> Self {
        Self { settler }
    }
}

#[async_trait::async_trait]
impl CommandHandler<CancelEmailChange> for CancelEmailChangeHandler {
    async fn handle(&self, command: CancelEmailChange) -> Result<(), EmailChangeTokenError> {
        self.settler
            .settle(RequestKind::Cancel, &command.token, Locale::default())
            .await
    }
}

#[cfg(test)]
mod tests;
