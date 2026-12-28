//! The decoded message, the handler contract and the registry that maps event types to handlers.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use shared_domain::port::consumption::{IncomingRecord, MessageKey};
use shared_domain::value_object::uuid::Uuid;

/// Why a record is not an envelope. The message never holds a part of the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// The value is not a JSON object.
    #[error("the record is not a JSON object")]
    NotAnObject,
    /// The member `id` is missing or is not a UUID.
    #[error("the envelope has no valid id")]
    InvalidId,
    /// The member `type` is missing or is not a string.
    #[error("the envelope has no type")]
    MissingType,
}

/// A record that was decoded: its identity and its envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumedMessage {
    /// The identity of the message for idempotence.
    pub key: MessageKey,
    /// The topic it was read from.
    pub topic: String,
    /// The whole envelope: `id`, `type`, `occurredAt` and `data` (and `userId` of a notification).
    pub envelope: Value,
}

impl ConsumedMessage {
    /// Decodes the value of `record`.
    ///
    /// # Errors
    ///
    /// [`DecodeError`] when the value is not an envelope object with an `id` and a `type`.
    pub fn decode(record: &IncomingRecord) -> Result<Self, DecodeError> {
        let envelope: Value = serde_json::from_slice(&record.payload)
            .map_err(|_malformed| DecodeError::NotAnObject)?;
        let object = envelope.as_object().ok_or(DecodeError::NotAnObject)?;
        let event_id = object
            .get("id")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse(text).ok())
            .ok_or(DecodeError::InvalidId)?;
        let event_type = object
            .get("type")
            .and_then(Value::as_str)
            .ok_or(DecodeError::MissingType)?
            .to_owned();
        Ok(Self {
            key: MessageKey {
                event_id,
                event_type,
            },
            topic: record.topic.clone(),
            envelope,
        })
    }
}

/// Why a handler did not apply a message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HandlerError {
    /// A dependency failed; another attempt can succeed.
    #[error("{0}")]
    Transient(String),
    /// The message can never be applied: another attempt would fail the same way.
    #[error("{0}")]
    Permanent(String),
}

impl HandlerError {
    /// The value of the header `x-error-class`.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Transient(_) => "transient",
            Self::Permanent(_) => "permanent",
        }
    }
}

/// Applies one kind of message. A handler is called again for a message that failed, and must give
/// the same result for the same message, but it is called once for a message that succeeded.
#[async_trait::async_trait]
pub trait MessageHandler: std::fmt::Debug + Send + Sync {
    /// Applies `message`.
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError>;
}

/// A second handler was registered for one event type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a handler for the event type `{0}` is registered twice")]
pub struct DuplicateHandler(pub String);

/// The handlers of a worker, by event type. A message of a type with no handler is skipped.
#[derive(Debug, Clone, Default)]
pub struct HandlerRegistry {
    handlers: BTreeMap<String, Arc<dyn MessageHandler>>,
}

impl HandlerRegistry {
    /// A registry with no handler.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `handler` for `event_type`.
    ///
    /// # Errors
    ///
    /// [`DuplicateHandler`] when the type already has one: a worker stops at start-up rather than
    /// lose one of the two.
    pub fn register(
        mut self,
        event_type: &str,
        handler: Arc<dyn MessageHandler>,
    ) -> Result<Self, DuplicateHandler> {
        if self
            .handlers
            .insert(event_type.to_owned(), handler)
            .is_some()
        {
            return Err(DuplicateHandler(event_type.to_owned()));
        }
        Ok(self)
    }

    /// The handler of `event_type`.
    #[must_use]
    pub fn get(&self, event_type: &str) -> Option<Arc<dyn MessageHandler>> {
        self.handlers.get(event_type).map(Arc::clone)
    }

    /// The number of registered handlers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    /// Whether no handler is registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }
}

#[cfg(test)]
mod tests;
