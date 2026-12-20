//! The removal of an account: the port that deletes it in one transaction, and the hook that
//! other contexts and later stories use to remove their own rows of the user in that transaction.
//!
//! The transaction is opaque to the code that calls the port: only the adapter that owns it, and
//! the cleanups written for that adapter, know its concrete type and reach it through
//! [`DeletionTransaction::as_any_mut`].

use std::any::Any;
use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Classified, ErrorClass};

use crate::session::RevocationReason;
use crate::user::{User, UserRepositoryError};

/// The reason recorded on the sessions and the refresh tokens that the deletion revokes.
pub const REVOCATION_REASON: RevocationReason = RevocationReason::UserInitiated;

/// The transaction in which an account is removed, as a cleanup sees it.
pub trait DeletionTransaction: Send {
    /// The concrete transaction of the adapter, for a cleanup written for that adapter.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Removes what a context keeps about a user, inside the transaction of the deletion.
///
/// A failure rolls the whole deletion back.
#[async_trait::async_trait]
pub trait UserDeletionCleanup: std::fmt::Debug + Send + Sync {
    /// Removes the rows of `user` that this cleanup owns.
    ///
    /// # Errors
    ///
    /// Any error; the deletion is rolled back.
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError>;
}

/// What one deletion does, besides running the cleanups.
#[derive(Debug)]
pub struct AccountRemoval {
    /// The account as it was read.
    pub user: User,
    /// When the sessions and the refresh tokens of the account are revoked.
    pub revoked_at: SystemTime,
    /// The events of the deletion, written to the outbox in the same transaction.
    pub outbox: Vec<OutboxMessage>,
}

/// An account could not be removed.
#[derive(Debug, thiserror::Error)]
pub enum AccountRemovalError {
    /// The account is gone already: another request removed it first.
    #[error("the account does not exist")]
    Gone,
    /// The store could not answer.
    #[error("the user store is unavailable")]
    Unavailable,
    /// A cleanup failed.
    #[error("a deletion cleanup failed")]
    Cleanup(#[source] BoxError),
}

impl Classified for AccountRemovalError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Gone => ErrorClass::NotFound,
            Self::Unavailable | Self::Cleanup(_) => ErrorClass::Transient,
        }
    }
}

/// Removes an account.
#[async_trait::async_trait]
pub trait AccountRemover: std::fmt::Debug + Send + Sync {
    /// In one transaction: revokes the sessions and the refresh tokens of the user, removes its
    /// rows, runs every cleanup, and writes the outbox messages. Nothing is kept when a step
    /// fails.
    ///
    /// # Errors
    ///
    /// [`AccountRemovalError::Gone`] when the account does not exist any more,
    /// [`AccountRemovalError::Unavailable`] when the store fails,
    /// [`AccountRemovalError::Cleanup`] when a cleanup fails.
    async fn remove(
        &self,
        removal: &AccountRemoval,
        cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError>;
}

/// Finds the accounts that nobody confirmed, for the reaper that removes them.
///
/// An account is confirmed by the token of its confirmation mail or by the completion of an e-mail
/// change; a passkey or a provider account confirms nothing, so none of them keeps an account from
/// the reaper (security finding SEC-19).
#[async_trait::async_trait]
pub trait UnconfirmedAccounts: std::fmt::Debug + Send + Sync {
    /// The accounts that are still unconfirmed and were created before `before`, oldest first, at
    /// most `limit` of them.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::Unavailable`] when the store cannot answer.
    async fn unconfirmed_before(
        &self,
        before: SystemTime,
        limit: u32,
    ) -> Result<Vec<User>, UserRepositoryError>;
}

#[cfg(test)]
mod tests;
