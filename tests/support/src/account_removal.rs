//! Account-removal double.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover, DeletionTransaction, UserDeletionCleanup,
};
use user_domain::user::UserRepository;

/// The transaction that [`FakeAccountRemover`] hands to the cleanups.
#[derive(Debug, Default)]
pub struct FakeTransaction {
    /// What the cleanups noted, in the order they ran.
    pub notes: Vec<String>,
}

impl DeletionTransaction for FakeTransaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// What one removal wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// The identifier of the removed user.
    pub user_id: String,
    /// When the sessions were revoked.
    pub revoked_at: SystemTime,
    /// The outbox messages of the removal.
    pub outbox: Vec<OutboxMessage>,
    /// What the cleanups noted in the transaction.
    pub notes: Vec<String>,
}

/// Removes users from a repository, runs the cleanups on a [`FakeTransaction`] and records what it
/// did. The user is removed only when every cleanup succeeded, as a rollback would leave it.
#[derive(Debug)]
pub struct FakeAccountRemover {
    users: Arc<dyn UserRepository>,
    unavailable: bool,
    removed: Mutex<Vec<Removed>>,
}

impl FakeAccountRemover {
    /// A remover over `users`.
    #[must_use]
    pub fn new(users: Arc<impl UserRepository + 'static>) -> Self {
        Self {
            users,
            unavailable: false,
            removed: Mutex::new(Vec::new()),
        }
    }

    /// The same remover, answering [`AccountRemovalError::Unavailable`] to every call.
    #[must_use]
    pub const fn unavailable(mut self) -> Self {
        self.unavailable = true;
        self
    }

    /// The removals that happened, in order.
    #[must_use]
    pub fn removed(&self) -> Vec<Removed> {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Removed>> {
        self.removed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl AccountRemover for FakeAccountRemover {
    async fn remove(
        &self,
        removal: &AccountRemoval,
        cleanups: &[Arc<dyn UserDeletionCleanup>],
    ) -> Result<(), AccountRemovalError> {
        if self.unavailable {
            return Err(AccountRemovalError::Unavailable);
        }
        let mut transaction = FakeTransaction::default();
        for cleanup in cleanups {
            cleanup
                .cleanup(&mut transaction, &removal.user)
                .await
                .map_err(AccountRemovalError::Cleanup)?;
        }
        self.users
            .delete(&removal.user)
            .await
            .map_err(|_unavailable| AccountRemovalError::Unavailable)?;
        self.lock().push(Removed {
            user_id: removal.user.id().to_string(),
            revoked_at: removal.revoked_at,
            outbox: removal.outbox.clone(),
            notes: transaction.notes,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
