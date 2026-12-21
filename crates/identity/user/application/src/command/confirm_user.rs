//! Confirms an account with the token of its mail (`ConfirmUserProcessor`,
//! `ConfirmUserCommandHandler` and `UserConfirmedEventSubscriber`).
//!
//! The token is single use: the account is confirmed, its events are written and the token is
//! deleted in one transaction, so a second request with the same token, or a second one that races
//! the first, finds nothing. A token that has expired, or was issued for an address that the
//! account no longer has, finds nothing either.

pub mod error;
pub mod target;

use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::user_event_message;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AggregateRoot as _, Clock, Command, CommandHandler, UuidGenerator};
use user_domain::confirmation::{ConfirmationStore, Consumption};
use user_domain::user::{EventContext, User, UserRecord, UserUpdated};

pub use error::ConfirmUserError;
pub use target::{ConfirmationFound, ConfirmationTarget, ConfirmationTargetHandler, TokenLookup};

/// Confirms the account that a [`ConfirmationTarget`] found.
///
/// The command carries what the query read, so the request reads the token and the account once.
/// The conditional delete of the token in the transaction stays the race guard: it finds nothing
/// when the token was used, expired or issued for another address in the meantime.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmUser {
    /// The digest of the token, as stored.
    pub token_hash: String,
    /// The account as the query read it.
    pub user: UserRecord,
}

impl std::fmt::Debug for ConfirmUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmUser").finish_non_exhaustive()
    }
}

impl Command for ConfirmUser {
    type Error = ConfirmUserError;
    const NAME: &'static str = "ConfirmUser";
}

/// What the handler needs from the outside.
#[derive(Debug, Clone)]
pub struct ConfirmUserPorts {
    /// The confirmation tokens.
    pub confirmations: Arc<dyn ConfirmationStore>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Handles [`ConfirmUser`].
#[derive(Debug, Clone)]
pub struct ConfirmUserHandler {
    ports: ConfirmUserPorts,
    events_topic: String,
}

impl ConfirmUserHandler {
    /// The handler over `ports`; the events go to `events_topic`.
    #[must_use]
    pub const fn new(ports: ConfirmUserPorts, events_topic: String) -> Self {
        Self {
            ports,
            events_topic,
        }
    }

    async fn confirm(&self, command: ConfirmUser) -> Result<(), ConfirmUserError> {
        let mut user = User::restore(command.user);
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        user.confirm(&command.token_hash, context);
        user.record_user_updated(None, false, context);
        let consumption = Consumption {
            outbox: self.outbox(&mut user)?,
            user,
            token_hash: command.token_hash,
            now,
        };
        if self.ports.confirmations.consume(&consumption).await? {
            Ok(())
        } else {
            Err(ConfirmUserError::TokenNotFound)
        }
    }

    /// The envelopes of the events of `user`: the id of the user and the event name, never the
    /// address or the token.
    fn outbox(&self, user: &mut User) -> Result<Vec<OutboxMessage>, ConfirmUserError> {
        user.pull_domain_events()
            .iter()
            .map(|event| {
                let id = event.aggregate_id().to_string();
                let data = if event.event_type() == UserUpdated::EVENT_TYPE {
                    json!({ "userId": id, "fullNameChanged": false })
                } else {
                    json!({ "userId": id })
                };
                user_event_message(&self.events_topic, event.as_ref(), &data)
                    .map_err(ConfirmUserError::Event)
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl CommandHandler<ConfirmUser> for ConfirmUserHandler {
    async fn handle(&self, command: ConfirmUser) -> Result<(), ConfirmUserError> {
        self.confirm(command).await
    }
}

#[cfg(test)]
mod tests;
