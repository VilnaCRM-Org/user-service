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
use user_domain::credential::TokenHash;
use user_domain::user::{EventContext, User, UserRepository, UserUpdated};

pub use error::ConfirmUserError;
pub use target::{ConfirmationTarget, ConfirmationTargetHandler, TokenLookup};

/// Confirms the account that `token` belongs to.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmUser {
    /// The token as the mail carried it.
    pub token: String,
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
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The confirmation tokens.
    pub confirmations: Arc<dyn ConfirmationStore>,
    /// Digests the token of the request.
    pub token_hash: Arc<dyn TokenHash>,
    /// The current time.
    pub clock: Arc<dyn Clock>,
    /// Identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
}

/// Handles [`ConfirmUser`].
#[derive(Debug, Clone)]
pub struct ConfirmUserHandler {
    ports: ConfirmUserPorts,
    lookup: TokenLookup,
    events_topic: String,
}

impl ConfirmUserHandler {
    /// The handler over `ports`; the events go to `events_topic`.
    #[must_use]
    pub fn new(ports: ConfirmUserPorts, events_topic: String) -> Self {
        let lookup = TokenLookup::new(
            Arc::clone(&ports.users),
            Arc::clone(&ports.confirmations),
            Arc::clone(&ports.token_hash),
            Arc::clone(&ports.clock),
        );
        Self {
            ports,
            lookup,
            events_topic,
        }
    }

    async fn confirm(&self, command: ConfirmUser) -> Result<(), ConfirmUserError> {
        let (token, mut user) = self.lookup.find(&command.token).await?;
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        user.confirm(&token.token_hash, context);
        user.record_user_updated(None, false, context);
        let consumption = Consumption {
            outbox: self.outbox(&mut user)?,
            user,
            token_hash: token.token_hash,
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
