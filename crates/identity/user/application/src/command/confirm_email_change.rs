//! Confirms an e-mail change (`ConfirmEmailChangeHandler`), for the mutation
//! `confirmEmailChangeUser`.
//!
//! The call is public: whoever holds the confirmation token that was mailed to the new address may
//! apply the change. The cancellation token cannot confirm.

use shared_domain::{Command, CommandHandler};
use user_domain::email_change::RequestKind;

use super::email_change::EmailChangeTokenError;
use super::email_change::settle::EmailChangeSettler;

/// Confirms the e-mail change of the confirmation token `token`.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmEmailChange {
    /// The token of the mail to the new address.
    pub token: String,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for ConfirmEmailChange {
    /// Leaves the token out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ConfirmEmailChange")
            .finish_non_exhaustive()
    }
}

impl Command for ConfirmEmailChange {
    type Error = EmailChangeTokenError;
    const NAME: &'static str = "ConfirmEmailChange";
}

/// Handles [`ConfirmEmailChange`].
#[derive(Debug, Clone)]
pub struct ConfirmEmailChangeHandler {
    settler: EmailChangeSettler,
}

impl ConfirmEmailChangeHandler {
    /// The handler over `settler`.
    #[must_use]
    pub const fn new(settler: EmailChangeSettler) -> Self {
        Self { settler }
    }
}

#[async_trait::async_trait]
impl CommandHandler<ConfirmEmailChange> for ConfirmEmailChangeHandler {
    async fn handle(&self, command: ConfirmEmailChange) -> Result<(), EmailChangeTokenError> {
        self.settler
            .settle(
                RequestKind::Confirm,
                &command.token,
                &command.client_address,
            )
            .await
    }
}

#[cfg(test)]
mod tests;
