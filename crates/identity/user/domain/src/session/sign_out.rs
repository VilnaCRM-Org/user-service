//! Signing out: the events that a sign-out raises and the port that revokes the sessions and
//! writes the events in one transaction.
//!
//! The PHP service revokes in one request and then publishes the event; a crash between the two
//! lost the event. The port writes the outbox rows in the transaction of the revocation, so the
//! event exists exactly when the revocation does.

use std::time::SystemTime;

use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{BoxError, Classified, DomainEvent, ErrorClass, Uuid};

use super::revocation::RevocationReason;
use super::store::{RevokedCount, SessionStoreError};

/// The reason that the event of a sign-out of one session carries.
pub const LOGOUT_REASON: RevocationReason = RevocationReason::Logout;

/// The reason that the sessions of a sign-out of every session are revoked with.
pub const SIGN_OUT_ALL_REASON: RevocationReason = RevocationReason::UserInitiated;

/// One session of a user was revoked (`user.session.revoked`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRevoked {
    /// Identifier of the event.
    pub event_id: Uuid,
    /// When it happened.
    pub occurred_at: SystemTime,
    /// The owner of the session.
    pub user_id: Uuid,
    /// The revoked session.
    pub session_id: String,
    /// The text of the reason.
    pub reason: &'static str,
}

impl SessionRevoked {
    /// The wire name of the event type.
    pub const EVENT_TYPE: &'static str = "user.session.revoked";
}

impl DomainEvent for SessionRevoked {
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

/// Every session of a user was revoked (`user.all_sessions_revoked`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllSessionsRevoked {
    /// Identifier of the event.
    pub event_id: Uuid,
    /// When it happened.
    pub occurred_at: SystemTime,
    /// The user whose sessions were revoked.
    pub user_id: Uuid,
    /// The text of the reason.
    pub reason: &'static str,
    /// How many sessions this call revoked.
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

/// A sign-out failed.
#[derive(Debug, thiserror::Error)]
pub enum SignOutError {
    /// The store could not answer.
    #[error("the session store failed")]
    Store(#[source] SessionStoreError),
    /// The events could not be built.
    #[error("the event of the sign-out could not be built")]
    Event(#[source] BoxError),
}

impl Classified for SignOutError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Store(error) => error.class(),
            Self::Event(_) => ErrorClass::Internal,
        }
    }
}

/// Builds the outbox rows of an event that depends on how many sessions were revoked.
pub type AllSessionsEvents<'a> =
    &'a (dyn Fn(RevokedCount) -> Result<Vec<OutboxMessage>, BoxError> + Send + Sync);

/// Revokes sessions and writes the events of the revocation in the same transaction.
#[async_trait::async_trait]
pub trait SessionSignOut: std::fmt::Debug + Send + Sync {
    /// Revokes the session `session_id` and every active refresh token of it. When the session
    /// exists, whatever its state, `outbox` is written too; answers whether it exists.
    ///
    /// # Errors
    ///
    /// [`SignOutError::Store`] when the store fails; nothing is kept then.
    async fn sign_out(
        &self,
        session_id: &str,
        at: SystemTime,
        outbox: &[OutboxMessage],
    ) -> Result<bool, SignOutError>;

    /// Revokes every active session of `user_id` and every active refresh token of the user with
    /// `reason`, and writes the rows that `events` builds from the count, in one transaction.
    ///
    /// # Errors
    ///
    /// [`SignOutError::Store`] when the store fails and [`SignOutError::Event`] when `events`
    /// fails; nothing is kept then.
    async fn sign_out_all(
        &self,
        user_id: &str,
        at: SystemTime,
        reason: RevocationReason,
        events: AllSessionsEvents<'_>,
    ) -> Result<RevokedCount, SignOutError>;
}

#[cfg(test)]
mod tests;
