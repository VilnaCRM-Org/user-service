//! The port that stores a registration: the account, its confirmation token, its events and its
//! mail, all or nothing.

use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;

use super::ConfirmationToken;
use crate::user::{User, UserRepositoryError};

/// Everything one registration writes in one transaction.
pub struct Registration {
    /// The new account.
    pub user: User,
    /// The token of its confirmation mail, as the digest.
    pub token: ConfirmationToken,
    /// The envelopes of the events the account recorded.
    pub outbox: Vec<OutboxMessage>,
    /// The mails to deliver.
    pub mails: Vec<MailIntent>,
}

impl std::fmt::Debug for Registration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registration")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// Stores registrations.
#[async_trait::async_trait]
pub trait RegistrationStore: std::fmt::Debug + Send + Sync {
    /// Inserts the account, the token, the outbox rows and the mail intents in one transaction;
    /// nothing is stored when one of them fails.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::DuplicateEmail`] when another account owns the normalised address,
    /// [`UserRepositoryError::Unavailable`] when the store fails.
    async fn register(&self, registration: &Registration) -> Result<(), UserRepositoryError>;

    /// Inserts every registration of a batch, with their tokens, outbox rows and mail intents, in
    /// one transaction: when one of them fails, none is stored.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::DuplicateEmail`] when another account owns the normalised address of
    /// one of them, [`UserRepositoryError::Unavailable`] when the store fails.
    async fn register_all(&self, registrations: &[Registration])
    -> Result<(), UserRepositoryError>;
}

#[cfg(test)]
mod tests;
