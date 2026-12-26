//! Deletes an account, with the access rules of the PHP `User` resource.
//!
//! The delete operation is granted to `ROLE_USER` and to the owner of the record only. The record
//! is read first, so a missing user is a 404 for any signed-in caller and another user's record a
//! 403, as for the reads. The owner then owes the step-up of a sensitive change: a recent sign-in
//! and, when the account has two-factor authentication on, a code. The deletion removes the user, revokes its sessions and refresh tokens,
//! runs the registered cleanups and writes `UserDeleted` to the outbox, all in one transaction.
//! The avatar object is removed right after the commit, as the PHP handler does, and the subscribers
//! of the event remove it again (a repeated delete is harmless) and clear the caches.

use shared_domain::AuditLog;
use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::port::storage::ObjectStore;
use shared_domain::{AggregateRoot as _, Clock, Command, CommandHandler, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::deletion::{AccountRemoval, AccountRemovalError, AccountRemover};
use user_domain::user::{EventContext, User, UserRepository, UserRepositoryError};

use crate::audit;
use crate::command::upload_avatar::forget;
use crate::deletion::UserDeletionCleanups;
use crate::query::get_user::access::{owns, user_role};
use crate::step_up::{StepUp, StepUpError};

/// Deletes the user `id` for `caller`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeleteUser {
    /// The identifier as the client wrote it.
    pub id: String,
    /// Who asks; `None` is anonymous.
    pub caller: Option<Principal>,
    /// The second-factor code, when the client sent it.
    pub two_factor_code: Option<String>,
    /// The address of the client as the service read it, for the audit line.
    pub client_address: String,
}

impl std::fmt::Debug for DeleteUser {
    /// Prints who is deleted and leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeleteUser")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Command for DeleteUser {
    type Error = UserDeletionError;
    const NAME: &'static str = "DeleteUser";
}

/// A user could not be deleted.
#[derive(Debug, thiserror::Error)]
pub enum UserDeletionError {
    /// No user has the identifier.
    #[error("user not found")]
    NotFound,
    /// The caller may not delete this record: it is anonymous, lacks the role or is not the owner.
    #[error("access denied")]
    Forbidden,
    /// The step-up check refused the deletion.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// The user store could not answer.
    #[error("the user store is unavailable")]
    Unavailable(#[source] UserRepositoryError),
    /// The removal failed and nothing was removed.
    #[error("the account could not be removed")]
    Removal(#[source] AccountRemovalError),
    /// The envelope of the event is not acceptable.
    #[error("the event of the deletion could not be written")]
    Event(#[source] EnvelopeError),
}

/// What the handler needs.
#[derive(Debug, Clone)]
pub struct DeleteUserPorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// Finds the user to delete.
    pub users: Arc<dyn UserRepository>,
    /// Removes the account in one transaction.
    pub remover: Arc<dyn AccountRemover>,
    /// The step-up checks of the deletion.
    pub step_up: StepUp,
    /// The cleanups of the other stories, run in that transaction.
    pub cleanups: UserDeletionCleanups,
    /// Keeps the images; the avatar of the deleted user is removed from it.
    pub store: Arc<dyn ObjectStore>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifier of the event.
    pub ids: Arc<dyn UuidGenerator>,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Handles [`DeleteUser`].
#[derive(Debug, Clone)]
pub struct DeleteUserHandler {
    ports: DeleteUserPorts,
}

impl DeleteUserHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: DeleteUserPorts) -> Self {
        Self { ports }
    }

    async fn delete(&self, command: DeleteUser) -> Result<(), UserDeletionError> {
        let caller = command.caller.as_ref();
        let principal = user_role(caller).ok_or(UserDeletionError::Forbidden)?;
        let mut user = self
            .ports
            .users
            .find_by_id(&command.id)
            .await
            .map_err(UserDeletionError::Unavailable)?
            .ok_or(UserDeletionError::NotFound)?;
        if !owns(caller, &user) {
            return Err(UserDeletionError::Forbidden);
        }
        self.ports
            .step_up
            .assert_step_up(principal, &user, command.two_factor_code.as_deref())
            .await?;
        let avatar = user.avatar_key().cloned();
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
        self.ports
            .remover
            .remove(&removal, self.ports.cleanups.all())
            .await
            .map_err(|error| match error {
                AccountRemovalError::Gone => UserDeletionError::NotFound,
                failure @ (AccountRemovalError::Unavailable | AccountRemovalError::Cleanup(_)) => {
                    UserDeletionError::Removal(failure)
                }
            })?;
        if let Some(key) = &avatar {
            forget(self.ports.store.as_ref(), key).await;
        }
        Ok(())
    }

    /// The envelopes of the events of `user`: the id of the user and the key of the avatar object
    /// that the subscriber of the event removes, never the address.
    fn outbox(&self, user: &mut User) -> Result<Vec<OutboxMessage>, UserDeletionError> {
        let avatar_key = user.avatar_key().map(|key| key.as_str().to_owned());
        user.pull_domain_events()
            .iter()
            .map(|event| {
                let data = json!({
                    "userId": event.aggregate_id().to_string(),
                    "avatarKey": avatar_key,
                });
                user_event_message(&self.ports.events_topic, event.as_ref(), &data)
                    .map_err(UserDeletionError::Event)
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl CommandHandler<DeleteUser> for DeleteUserHandler {
    async fn handle(&self, command: DeleteUser) -> Result<(), UserDeletionError> {
        let caller = (
            command
                .caller
                .as_ref()
                .map(|caller| caller.subject().to_owned()),
            command
                .caller
                .as_ref()
                .and_then(|caller| caller.session_id())
                .map(str::to_owned),
        );
        let client_address = command.client_address.clone();
        self.delete(command).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                caller.0.as_deref(),
                caller.1.as_deref(),
                &client_address,
                error.refusal(),
            );
        })
    }
}

impl UserDeletionError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::StepUp(error) => error.refusal(),
            Self::NotFound | Self::Unavailable(..) | Self::Removal(..) | Self::Event(..) => None,
        }
    }
}

#[cfg(test)]
mod tests;
