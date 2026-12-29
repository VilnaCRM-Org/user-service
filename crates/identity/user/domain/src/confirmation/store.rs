//! The port that reads, consumes and replaces the confirmation token of a user.

use std::time::SystemTime;

use shared_domain::Uuid;
use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;

use super::{ConfirmationToken, MailedWriteError};
use crate::user::{User, UserRepositoryError};

/// What the confirmation of an account writes in one transaction.
pub struct Consumption {
    /// The account, already confirmed.
    pub user: User,
    /// The digest of the token that confirms it.
    pub token_hash: String,
    /// The envelopes of the events the account recorded.
    pub outbox: Vec<OutboxMessage>,
    /// The moment of the confirmation; a token that expired by then confirms nobody.
    pub now: SystemTime,
}

impl std::fmt::Debug for Consumption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Consumption")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// What a resend writes in one transaction: the new token and the mail that carries it.
#[derive(Debug, Clone)]
pub struct Replacement {
    /// The token the user had when the resend was decided; `None` when it had none.
    pub previous: Option<ConfirmationToken>,
    /// The new token, as the digest.
    pub next: ConfirmationToken,
    /// The mails to deliver.
    pub mails: Vec<MailIntent>,
}

/// Reads, consumes and replaces confirmation tokens.
#[async_trait::async_trait]
pub trait ConfirmationStore: std::fmt::Debug + Send + Sync {
    /// The token whose digest is `token_hash`, expired or not.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError>;

    /// The token of the user, expired or not.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn find_by_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError>;

    /// Deletes the token, stores the account and appends its events in one transaction, and says
    /// whether it did. A token that is gone, has expired or was issued for another address than
    /// the one the account has now confirms nobody: nothing is stored and the answer is `false`,
    /// so a token works once even when two requests race.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn consume(&self, consumption: &Consumption) -> Result<bool, UserRepositoryError>;

    /// Replaces the token of the user and writes the mails in one transaction, and says whether it
    /// did. When the user's token is no longer `previous` (another resend came first) nothing is
    /// written and the answer is `false`.
    ///
    /// # Errors
    ///
    /// [`MailedWriteError::Store`] when the store fails, [`MailedWriteError::Limit`] when the
    /// sign-up mails of the day are used up.
    async fn replace(&self, replacement: &Replacement) -> Result<bool, MailedWriteError>;
}

#[cfg(test)]
mod tests;
