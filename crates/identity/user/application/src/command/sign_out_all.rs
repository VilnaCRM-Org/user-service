//! Sign-out of every session of the caller (`SignOutAllCommandHandler` of the PHP service).
//!
//! Every active session of the user and every active refresh token of the user are revoked with
//! the reason `user_initiated`, and the event `user.all_sessions_revoked` with the number of
//! sessions this call revoked is written to the outbox in the same transaction, also when that
//! number is zero.

use serde_json::json;
use shared_application::outbox::user_event_message;
use shared_domain::BoxError;
use user_domain::access_token::Principal;
use user_domain::session::AllSessionsRevoked;
use user_domain::session::sign_out::{SIGN_OUT_ALL_REASON, SignOutError};

use crate::audit;
use crate::session_guard::SessionGuard;

use super::sign_out::{SignOutFailure, SignOutPorts, audit_event, user_of};

/// Signs the caller out of every session.
#[derive(Debug, Clone)]
pub struct SignOutAllHandler {
    ports: SignOutPorts,
    session: SessionGuard,
}

impl SignOutAllHandler {
    /// The handler over `ports`, for callers whose session `session` still holds.
    #[must_use]
    pub const fn new(ports: SignOutPorts, session: SessionGuard) -> Self {
        Self { ports, session }
    }

    /// Revokes every session and refresh token of the user of the token of `caller`, who calls
    /// from `client_address`.
    ///
    /// # Errors
    ///
    /// [`SignOutFailure::Unauthenticated`] for a token without a user or with a session that
    /// ended and [`SignOutFailure::Failed`] when a store fails.
    pub async fn sign_out_all(
        &self,
        caller: &Principal,
        client_address: &str,
    ) -> Result<(), SignOutFailure> {
        let user_id = user_of(caller)?;
        let holds = self.session.holds(caller).await;
        if !holds.map_err(SignOutError::Store)? {
            audit::refused_change(
                self.ports.audit.as_ref(),
                Some(caller.subject()),
                caller.session_id(),
                client_address,
                Some("unauthenticated"),
            );
            return Err(SignOutFailure::Unauthenticated);
        }
        let now = self.ports.clock.now();
        let event_id = self.ports.ids.generate();
        let topic = self.ports.events_topic.as_str();
        let events = |revoked: user_domain::session::RevokedCount| -> Result<_, BoxError> {
            let event = AllSessionsRevoked {
                event_id,
                occurred_at: now,
                user_id,
                reason: SIGN_OUT_ALL_REASON.as_str().to_owned(),
                revoked_count: revoked.sessions,
            };
            let data = json!({
                "userId": user_id.to_string(),
                "reason": event.reason,
                "revokedCount": event.revoked_count,
            });
            Ok(vec![user_event_message(topic, &event, &data)?])
        };
        let revoked = self
            .ports
            .sessions
            .sign_out_all(&user_id.to_string(), now, SIGN_OUT_ALL_REASON, &events)
            .await?;
        // Another request can end the last session after the check above; then nothing is revoked here.
        if revoked.sessions > 0 {
            self.ports.audit.record(&audit::from_address(
                audit_event(user_id, None, SIGN_OUT_ALL_REASON.as_str()),
                client_address,
            ));
        }
        Ok(())
    }
}
