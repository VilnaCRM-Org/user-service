//! Removes the accounts that nobody confirmed (security finding SEC-19).
//!
//! A person who registers an address that is not theirs holds it until the owner confirms, which
//! the owner never does; the registration is a squatter. The reaper removes the accounts that are
//! still unconfirmed `UNCONFIRMED_ACCOUNT_TTL` after their creation, through the removal of an
//! account that `DELETE /api/users/{id}` uses: in one transaction the sessions and the refresh
//! tokens are revoked, the rows of the user are removed, every registered cleanup runs (passkeys,
//! provider accounts, OAuth credentials, reset tokens, e-mail changes) and `UserDeleted` goes to
//! the outbox, from where the subscribers remove the avatar object and clear the caches.
//!
//! No credential keeps an account from the reaper: the token of the confirmation mail and the
//! completion of an e-mail change are the only ways to confirm, and a passkey or a provider account
//! proves nothing about the address (a provider account is never linked to an unconfirmed account,
//! and a squatter can register a passkey of their own at the sign-up).
//!
//! The run is bounded: at most [`RUN_LIMIT`] accounts, [`BATCH`] at a time; the next run continues.
//! The account is read first and removed after, so an account that is confirmed in between is
//! still removed; the window is the time of one transaction and the owner can register again.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AggregateRoot as _, Clock, UuidGenerator};
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover, UnconfirmedAccounts,
};
use user_domain::user::{EventContext, User, UserRepositoryError};

use crate::deletion::UserDeletionCleanups;

/// Accounts one query reads.
pub const BATCH: u32 = 100;

/// Accounts one run removes at most.
pub const RUN_LIMIT: u64 = 10_000;

/// An account could not be removed; the accounts removed before it stay removed.
#[derive(Debug, thiserror::Error)]
pub enum ReapError {
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Users(#[source] UserRepositoryError),
    /// The removal failed and nothing of that account was removed.
    #[error("an account could not be removed")]
    Removal(#[source] AccountRemovalError),
    /// The envelope of the event is not acceptable.
    #[error("the event of the removal could not be written")]
    Event(#[source] EnvelopeError),
}

/// What the reaper needs.
#[derive(Debug, Clone)]
pub struct UnconfirmedAccountReaperPorts {
    /// Finds the accounts that nobody confirmed.
    pub accounts: Arc<dyn UnconfirmedAccounts>,
    /// Removes an account in one transaction.
    pub remover: Arc<dyn AccountRemover>,
    /// The cleanups of the other stories, run in that transaction: the ones of `DELETE /api/users/{id}`.
    pub cleanups: UserDeletionCleanups,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifier of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Removes the accounts that are unconfirmed past their time to live.
#[derive(Debug, Clone)]
pub struct UnconfirmedAccountReaper {
    ports: UnconfirmedAccountReaperPorts,
}

impl UnconfirmedAccountReaper {
    /// The reaper over `ports`.
    #[must_use]
    pub const fn new(ports: UnconfirmedAccountReaperPorts) -> Self {
        Self { ports }
    }

    /// Removes the accounts created more than `ttl` before `before` that are still unconfirmed, and
    /// answers how many it removed.
    ///
    /// # Errors
    ///
    /// [`ReapError`] for the first account that could not be removed or read; a run that fails
    /// removes no further account.
    pub async fn reap(&self, before: SystemTime, ttl: Duration) -> Result<u64, ReapError> {
        let cutoff = before.checked_sub(ttl).unwrap_or(SystemTime::UNIX_EPOCH);
        let mut removed = 0_u64;
        while removed < RUN_LIMIT {
            let batch = self
                .ports
                .accounts
                .unconfirmed_before(cutoff, BATCH)
                .await
                .map_err(ReapError::Users)?;
            let full = batch.len() >= usize::try_from(BATCH).unwrap_or(usize::MAX);
            removed = removed.saturating_add(self.remove_all(batch).await?);
            if !full {
                break;
            }
        }
        Ok(removed)
    }

    async fn remove_all(&self, accounts: Vec<User>) -> Result<u64, ReapError> {
        let mut removed = 0_u64;
        for user in accounts {
            if self.remove(user).await? {
                removed = removed.saturating_add(1);
            }
        }
        Ok(removed)
    }

    /// Removes `user` as the deletion of an account does; `false` when another request removed it
    /// first.
    async fn remove(&self, mut user: User) -> Result<bool, ReapError> {
        let now = self.ports.clock.now();
        user.delete(EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        });
        let outbox = self.outbox(&mut user)?;
        let removal = AccountRemoval {
            user,
            revoked_at: now,
            outbox,
        };
        match self
            .ports
            .remover
            .remove(&removal, self.ports.cleanups.all())
            .await
        {
            Ok(()) => Ok(true),
            Err(AccountRemovalError::Gone) => Ok(false),
            Err(failure @ (AccountRemovalError::Unavailable | AccountRemovalError::Cleanup(_))) => {
                Err(ReapError::Removal(failure))
            }
        }
    }

    /// The envelopes of the events of `user`: the id of the user and the key of the avatar object
    /// that the subscriber of the event removes, never the address.
    fn outbox(&self, user: &mut User) -> Result<Vec<OutboxMessage>, ReapError> {
        let avatar_key = user.avatar_key().map(|key| key.as_str().to_owned());
        user.pull_domain_events()
            .iter()
            .map(|event| {
                let data = json!({
                    "userId": event.aggregate_id().to_string(),
                    "avatarKey": avatar_key,
                });
                user_event_message(&self.ports.events_topic, event.as_ref(), &data)
                    .map_err(ReapError::Event)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
