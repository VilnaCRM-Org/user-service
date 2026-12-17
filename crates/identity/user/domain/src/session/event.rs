//! The events of the sessions of a user.

use std::time::SystemTime;

use shared_domain::{DomainEvent, Uuid};

/// Every session of a user was revoked at once, for one reason (`user.all_sessions_revoked`).
///
/// The count is of the sessions that were active and are revoked now; it is `0` when the user had
/// none, and the event is raised all the same, as in PHP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllSessionsRevoked {
    /// Identifier of the event.
    pub event_id: Uuid,
    /// When it happened.
    pub occurred_at: SystemTime,
    /// Identifier of the user.
    pub user_id: Uuid,
    /// The text of the revocation reason.
    pub reason: String,
    /// How many sessions were revoked.
    pub revoked_count: u64,
}

impl AllSessionsRevoked {
    /// The wire name of the event type.
    pub const EVENT_TYPE: &'static str = "user.all_sessions_revoked";
}

impl DomainEvent for AllSessionsRevoked {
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
        Self::EVENT_TYPE
    }
}

#[cfg(test)]
mod tests;
