//! The events of a social identity change (`SocialIdentityLinkedEvent`,
//! `SocialIdentityUnlinkedEvent`) and the publisher that builds and stores them.
//!
//! Both carry the id of the user, the provider and the session that made the change, and never the
//! provider account id. They go to the outbox, which relays them to the events topic; the PHP
//! service published them to the event bus, where a subscriber wrote the notice to the owner.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Clock, DomainEvent, Uuid, UuidGenerator};
use user_domain::social::{EventsFailed, SocialEventSink, SocialProvider};

/// Which change an event tells about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// A provider account was linked.
    Linked,
    /// A provider account was unlinked.
    Unlinked,
}

impl Change {
    /// The wire name of the event type.
    #[must_use]
    pub const fn event_type(self) -> &'static str {
        match self {
            Self::Linked => "oauth.social_identity_linked",
            Self::Unlinked => "oauth.social_identity_unlinked",
        }
    }
}

/// A provider account was linked to a user or unlinked from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialIdentityChanged {
    /// Which change it is.
    pub change: Change,
    /// Identifier of the event.
    pub event_id: Uuid,
    /// When it happened.
    pub occurred_at: SystemTime,
    /// The user whose account changed.
    pub user_id: Uuid,
    /// The provider of the account.
    pub provider: SocialProvider,
    /// The session that made the change.
    pub session_id: String,
}

impl DomainEvent for SocialIdentityChanged {
    fn event_id(&self) -> Uuid {
        self.event_id
    }

    fn aggregate_id(&self) -> Uuid {
        self.user_id
    }

    fn occurred_at(&self) -> SystemTime {
        self.occurred_at
    }

    fn event_type(&self) -> &'static str {
        self.change.event_type()
    }
}

impl SocialIdentityChanged {
    /// The envelope of the event for `topic`: the user, the provider and the session.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError`] when the time of the event cannot be written.
    pub fn message(&self, topic: &str) -> Result<OutboxMessage, EnvelopeError> {
        let data = json!({
            "userId": self.user_id.to_string(),
            "provider": self.provider.as_str(),
            "sessionId": self.session_id,
        });
        user_event_message(topic, self, &data)
    }
}

/// Builds the events of the changes and hands them to the outbox.
#[derive(Debug, Clone)]
pub struct SocialEvents {
    sink: Arc<dyn SocialEventSink>,
    topic: String,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
}

impl SocialEvents {
    /// The publisher over `sink`, for the events `topic`.
    #[must_use]
    pub fn new(
        sink: Arc<dyn SocialEventSink>,
        topic: String,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn UuidGenerator>,
    ) -> Self {
        Self {
            sink,
            topic,
            clock,
            ids,
        }
    }

    /// Publishes that `provider` was linked to or unlinked from the user `user_id` in the session
    /// `session_id`.
    ///
    /// # Errors
    ///
    /// [`EventsFailed`] when `user_id` is no identifier, the time cannot be written or the outbox
    /// fails.
    pub async fn publish(
        &self,
        change: Change,
        user_id: &str,
        provider: SocialProvider,
        session_id: &str,
    ) -> Result<(), EventsFailed> {
        let event = SocialIdentityChanged {
            change,
            event_id: self.ids.generate(),
            occurred_at: self.clock.now(),
            user_id: Uuid::parse(user_id).map_err(|_invalid| EventsFailed)?,
            provider,
            session_id: session_id.to_owned(),
        };
        let message = event.message(&self.topic).map_err(|_error| EventsFailed)?;
        self.sink.append(message).await
    }
}

#[cfg(test)]
mod tests;
