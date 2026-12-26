//! Sign-out of the current session (`SignOutCommandHandler` of the PHP service).
//!
//! The session and every refresh token of it are revoked, and the event `user.session.revoked`
//! with the reason `logout` is written to the outbox in the same transaction. The other sessions of
//! the user are left alone. Signing out twice is harmless: the second call revokes nothing new and
//! the event is written again, as in PHP.

use std::sync::Arc;

use serde_json::json;
use shared_application::outbox::envelope::{EnvelopeError, user_event_message};
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, Uuid, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::session::SessionSignOut;
use user_domain::session::sign_out::{LOGOUT_REASON, SessionRevoked, SignOutError};

use crate::audit;

/// Why a sign-out did not happen.
#[derive(Debug, thiserror::Error)]
pub enum SignOutFailure {
    /// The caller is not a user with a session: the token names no user or no session.
    #[error("Authentication required.")]
    Unauthenticated,
    /// A store failed or the event could not be built.
    #[error("the sign-out failed")]
    Failed(#[source] SignOutError),
}

impl From<SignOutError> for SignOutFailure {
    fn from(error: SignOutError) -> Self {
        Self::Failed(error)
    }
}

impl From<EnvelopeError> for SignOutFailure {
    fn from(error: EnvelopeError) -> Self {
        Self::Failed(SignOutError::Event(Box::new(error)))
    }
}

/// The driven ports of the two sign-outs.
#[derive(Debug, Clone)]
pub struct SignOutPorts {
    /// Revokes sessions and writes the outbox in one transaction.
    pub sessions: Arc<dyn SessionSignOut>,
    /// Source of the current time.
    pub clock: Arc<dyn Clock>,
    /// Source of the identifiers of events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The topic of the domain events.
    pub events_topic: String,
}

/// Signs the caller out of its current session.
#[derive(Debug, Clone)]
pub struct SignOutHandler {
    ports: SignOutPorts,
}

impl SignOutHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: SignOutPorts) -> Self {
        Self { ports }
    }

    /// Revokes the session of the token of `caller`, who calls from `client_address`, and its
    /// refresh tokens.
    ///
    /// # Errors
    ///
    /// [`SignOutFailure::Unauthenticated`] for a token without a user or a session and
    /// [`SignOutFailure::Failed`] when the store fails.
    pub async fn sign_out(
        &self,
        caller: &Principal,
        client_address: &str,
    ) -> Result<(), SignOutFailure> {
        let (user_id, session_id) = identify(caller)?;
        let now = self.ports.clock.now();
        let event = SessionRevoked {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
            user_id,
            session_id: session_id.to_owned(),
            reason: LOGOUT_REASON.as_str(),
        };
        let data = json!({
            "userId": user_id.to_string(),
            "sessionId": session_id,
            "reason": event.reason,
        });
        let message = user_event_message(&self.ports.events_topic, &event, &data)?;
        let revoked = self
            .ports
            .sessions
            .sign_out(session_id, now, &[message])
            .await?;
        // A session that is gone revokes nothing, and the store writes no event for it either.
        if revoked {
            self.ports.audit.record(&audit::from_address(
                audit_event(user_id, Some(session_id), LOGOUT_REASON.as_str()),
                client_address,
            ));
        }
        Ok(())
    }
}

/// The user and the session that the token of `caller` names.
pub(crate) fn identify(caller: &Principal) -> Result<(Uuid, &str), SignOutFailure> {
    let user_id =
        Uuid::parse(caller.subject()).map_err(|_not_a_user| SignOutFailure::Unauthenticated)?;
    let session_id = caller.session_id().ok_or(SignOutFailure::Unauthenticated)?;
    Ok((user_id, session_id))
}

/// The user of the token of `caller`, for a sign-out that needs no session.
pub(crate) fn user_of(caller: &Principal) -> Result<Uuid, SignOutFailure> {
    Uuid::parse(caller.subject()).map_err(|_not_a_user| SignOutFailure::Unauthenticated)
}

/// The audit event of a revocation.
pub(crate) fn audit_event(
    user_id: Uuid,
    session_id: Option<&str>,
    reason: &'static str,
) -> AuditEvent {
    let event = AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user_id));
    let event = match session_id.map(Uuid::parse) {
        Some(Ok(id)) => event.with_session(id),
        Some(Err(_)) | None => event,
    };
    event.with_reason(reason)
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
