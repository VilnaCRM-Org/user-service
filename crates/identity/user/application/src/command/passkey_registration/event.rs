//! The event of a registered passkey (`user.passkey_registered`).
//!
//! It carries the id of the user and nothing of the credential, so that the account notification
//! built from it holds no secret.

use std::time::SystemTime;

use serde_json::json;
use shared_application::outbox::{EnvelopeError, user_event_message};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{DomainEvent, Uuid};

/// The wire name of the event type.
pub const EVENT_TYPE: &str = "user.passkey_registered";

/// A passkey was added to the account of a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRegistered {
    /// Identifier of the event.
    pub event_id: Uuid,
    /// When it happened.
    pub occurred_at: SystemTime,
    /// The user whose account changed.
    pub user_id: Uuid,
}

impl DomainEvent for PasskeyRegistered {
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
        EVENT_TYPE
    }
}

impl PasskeyRegistered {
    /// The envelope of the event for `topic`.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError`] when the time of the event cannot be written.
    pub fn message(&self, topic: &str) -> Result<OutboxMessage, EnvelopeError> {
        user_event_message(topic, self, &json!({ "userId": self.user_id.to_string() }))
    }
}
