//! Confirms the two-factor setup (`ConfirmTwoFactorCommandHandler`): the first code of the
//! authenticator turns two-factor authentication on, issues the recovery codes and signs the other
//! sessions out.
//!
//! The time step of the code becomes the replay watermark of the account, overwriting the old value
//! (it belongs to a secret that is gone), so that the same code cannot sign in again within its
//! 30 s window (RFC 6238 section 5.2). The account with its watermark, the codes, the revocation
//! and the events are stored in one transaction.

use std::sync::Arc;
use std::time::SystemTime;

use crate::audit;
use crate::session_guard::SessionGuard;
use serde_json::json;
use shared_application::outbox::EnvelopeError;
use shared_application::outbox::user_event_message;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, DomainEvent, Uuid,
    UuidGenerator,
};
use user_domain::access_token::Principal;
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::two_factor::{Enabling, EventsFailed, TwoFactorEnrollment};
use user_domain::user::{AllSessionsRevoked, EventContext, User, UserRepository};

use super::two_factor::{
    CodeChecker, RecoveryCodeIssuer, TwoFactorError, messages_of, resolve_signed_in,
};

/// What the confirmation reads and writes.
#[derive(Debug, Clone)]
pub struct ConfirmPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The session of the caller.
    pub session: SessionGuard,
    /// Checks the code.
    pub checker: CodeChecker,
    /// Issues the recovery codes.
    pub issuer: RecoveryCodeIssuer,
    /// Stores the change.
    pub enrollment: Arc<dyn TwoFactorEnrollment>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
}

/// Confirms the setup of two-factor authentication of the caller.
#[derive(Debug, Clone)]
pub struct ConfirmTwoFactorHandler {
    ports: ConfirmPorts,
    events_topic: String,
}

impl ConfirmTwoFactorHandler {
    /// The handler over `ports`, which publishes its events on `events_topic`.
    #[must_use]
    pub const fn new(ports: ConfirmPorts, events_topic: String) -> Self {
        Self {
            ports,
            events_topic,
        }
    }

    /// Turns two-factor authentication on when `code` is a valid code of the secret of the setup,
    /// and returns the eight recovery codes, which are shown once. The audit lines name
    /// `client_address`, where `caller` calls from.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::AuthenticationRequired`] when the account is gone,
    /// [`TwoFactorError::AlreadyEnabled`] when two-factor authentication is on,
    /// [`TwoFactorError::SetupNotInitiated`] when no setup was started,
    /// [`TwoFactorError::CodeInvalid`] for a wrong code and [`TwoFactorError::Failed`] when a
    /// dependency fails. Nothing is stored for any of them.
    pub async fn confirm(
        &self,
        caller: &Principal,
        code: &str,
        client_address: &str,
    ) -> Result<Vec<String>, TwoFactorError> {
        self.turn_on(caller, code, client_address)
            .await
            .inspect_err(|error| {
                audit::refused_change(
                    self.ports.audit.as_ref(),
                    Some(caller.subject()),
                    caller.session_id(),
                    client_address,
                    error.refusal(),
                );
            })
    }

    async fn turn_on(
        &self,
        caller: &Principal,
        code: &str,
        client_address: &str,
    ) -> Result<Vec<String>, TwoFactorError> {
        let mut user =
            resolve_signed_in(self.ports.users.as_ref(), &self.ports.session, caller).await?;
        if user.is_two_factor_enabled() {
            return Err(TwoFactorError::AlreadyEnabled);
        }
        if user.two_factor_secret().is_none() {
            return Err(TwoFactorError::SetupNotInitiated);
        }
        let timestep = self.checked_step(&user, code, client_address)?;
        user.restart_totp_watermark(timestep);
        let now = self.ports.clock.now();
        user.enable_two_factor(EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        });
        let issued = self.ports.issuer.issue(&user.id().to_string()).await?;
        let recorded = user.pull_domain_events();
        let revocation = Revocation {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
            user_id: user.id(),
        };
        let events = |revoked: RevokedCount| {
            enabling_messages(&recorded, &self.events_topic, &revocation, revoked)
                .map_err(unwritable)
        };
        self.ports
            .enrollment
            .enable(
                &Enabling {
                    user: &user,
                    codes: &issued.hashed,
                    keep_session_id: caller.session_id(),
                    at: now,
                },
                &events,
            )
            .await?;
        self.audit_enabled(revocation.user_id, client_address);
        Ok(issued.plain)
    }

    /// The time step of `code`; a refusal is audited.
    fn checked_step(
        &self,
        user: &User,
        code: &str,
        client_address: &str,
    ) -> Result<i64, TwoFactorError> {
        self.ports
            .checker
            .verify_for_setup(user, code)
            .inspect_err(|_refused| {
                let subject = AuditSubject::User(user.id());
                self.ports.audit.record(&audit::from_address(
                    AuditEvent::new(AuditKind::TwoFactorFailure, subject).with_reason("setup"),
                    client_address,
                ));
            })
    }

    /// The two lines of a confirmation that succeeded.
    fn audit_enabled(&self, user_id: Uuid, client_address: &str) {
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::TwoFactorSuccess, AuditSubject::User(user_id))
                .with_reason("setup"),
            client_address,
        ));
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user_id))
                .with_reason(RevocationReason::TwoFactorEnabled.as_str()),
            client_address,
        ));
    }
}

/// The event that tells how many sessions the confirmation revoked, but for the count.
#[derive(Debug, Clone, Copy)]
struct Revocation {
    event_id: Uuid,
    occurred_at: SystemTime,
    user_id: Uuid,
}

/// The envelopes of the enabling: the events that the user recorded and the revocation of the
/// other sessions.
fn enabling_messages(
    recorded: &[Box<dyn DomainEvent>],
    topic: &str,
    revocation: &Revocation,
    revoked: RevokedCount,
) -> Result<Vec<OutboxMessage>, EnvelopeError> {
    let event = AllSessionsRevoked {
        event_id: revocation.event_id,
        occurred_at: revocation.occurred_at,
        user_id: revocation.user_id,
        reason: RevocationReason::TwoFactorEnabled.as_str().to_owned(),
        revoked_count: revoked.sessions,
    };
    let data = json!({
        "userId": revocation.user_id.to_string(),
        "reason": event.reason,
        "revokedCount": event.revoked_count,
    });
    let mut messages = messages_of(recorded, topic)?;
    messages.push(user_event_message(topic, &event, &data)?);
    Ok(messages)
}

/// The failure that the port of the enrollment knows: the cause is dropped, as the event is only
/// ever refused for its time.
const fn unwritable(_error: EnvelopeError) -> EventsFailed {
    EventsFailed
}

#[cfg(test)]
mod tests;
