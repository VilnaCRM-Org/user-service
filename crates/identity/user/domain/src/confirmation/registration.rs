//! The port that stores a registration: the account, its confirmation token, its events and its
//! mail, all or nothing.

use shared_domain::port::mail::MailIntent;
use shared_domain::port::outbox::OutboxMessage;

use super::{ConfirmationToken, MailedWriteError};
use crate::user::{PrivacyConsent, User};

/// Everything one registration writes in one transaction.
pub struct Registration {
    /// The new account.
    pub user: User,
    /// The consent of the visitor to the privacy text, when the client sent one.
    pub consent: Option<PrivacyConsent>,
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
    /// [`MailedWriteError::Store`] when another account owns the normalised address or the store
    /// fails, [`MailedWriteError::Limit`] when the sign-up mails of the day are used up.
    async fn register(&self, registration: &Registration) -> Result<(), MailedWriteError>;

    /// Inserts every registration of a batch, with their tokens, outbox rows and mail intents, in
    /// one transaction: when one of them fails, none is stored.
    ///
    /// # Errors
    ///
    /// [`MailedWriteError::Store`] when another account owns the normalised address of one of them
    /// or the store fails, [`MailedWriteError::Limit`] when the day has fewer sign-up mails left
    /// than the batch needs.
    async fn register_all(&self, registrations: &[Registration]) -> Result<(), MailedWriteError>;
}

#[cfg(test)]
mod tests;
