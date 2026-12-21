//! Domain event and subscriber contracts.

use crate::error::BoxError;
use crate::value_object::uuid::Uuid;

/// The identity and the time of an event, as every transport carries them.
///
/// The delivery identity of an event is the pair `(event_id, event_type)`: one command may raise
/// several events that share an `event_id` and differ in `event_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventMetadata {
    /// Identifier of the event.
    pub event_id: Uuid,
    /// Stable wire name of the event type.
    pub event_type: &'static str,
    /// When it happened.
    pub occurred_at: std::time::SystemTime,
}

/// A fact that happened in the domain.
pub trait DomainEvent: std::any::Any + std::fmt::Debug + Send + Sync {
    /// Identifier of the event.
    fn event_id(&self) -> Uuid;
    /// Identifier of the aggregate that recorded it.
    fn aggregate_id(&self) -> Uuid;
    /// When it happened.
    fn occurred_at(&self) -> std::time::SystemTime;
    /// Stable wire name of the event type.
    fn event_type(&self) -> &'static str;

    /// The identity and the time of the event.
    fn metadata(&self) -> EventMetadata {
        EventMetadata {
            event_id: self.event_id(),
            event_type: self.event_type(),
            occurred_at: self.occurred_at(),
        }
    }
}

/// Reacts to one event type.
#[async_trait::async_trait]
pub trait DomainEventSubscriber<E: DomainEvent>: Send + Sync + 'static {
    /// Handles one event.
    async fn handle(&self, event: &E) -> Result<(), BoxError>;
}

#[cfg(test)]
mod tests;
