//! Turns two-factor authentication off (`DisableTwoFactorCommandHandler`): a TOTP code or a
//! recovery code proves the owner, the secret and the recovery codes are removed.

use std::sync::Arc;

use crate::audit;
use crate::session_guard::SessionGuard;
use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, UuidGenerator};
use user_domain::access_token::Principal;
use user_domain::two_factor::TwoFactorEnrollment;
use user_domain::user::{EventContext, UserRepository};

use super::two_factor::{CodeChecker, Consumed, TwoFactorError, outbox_of, resolve_signed_in};

/// What turning two-factor authentication off reads and writes.
#[derive(Debug, Clone)]
pub struct DisablePorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The session of the caller.
    pub session: SessionGuard,
    /// Checks and spends the code.
    pub checker: CodeChecker,
    /// Stores the change.
    pub enrollment: Arc<dyn TwoFactorEnrollment>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifiers of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
}

/// Turns two-factor authentication of the caller off.
#[derive(Debug, Clone)]
pub struct DisableTwoFactorHandler {
    ports: DisablePorts,
    events_topic: String,
}

impl DisableTwoFactorHandler {
    /// The handler over `ports`, which publishes its events on `events_topic`.
    #[must_use]
    pub const fn new(ports: DisablePorts, events_topic: String) -> Self {
        Self {
            ports,
            events_topic,
        }
    }

    /// Turns two-factor authentication off when `code` is a valid TOTP code or recovery code. The
    /// code is spent, whichever it is, and the other sessions stay. The audit lines name
    /// `client_address`, where `caller` calls from.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::AuthenticationRequired`] when the account is gone,
    /// [`TwoFactorError::NotEnabled`] when two-factor authentication is off,
    /// [`TwoFactorError::CodeInvalid`] for a wrong, replayed or used code and
    /// [`TwoFactorError::Failed`] when a dependency fails.
    pub async fn disable(
        &self,
        caller: &Principal,
        code: &str,
        client_address: &str,
    ) -> Result<(), TwoFactorError> {
        self.turn_off(caller, code, client_address)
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

    async fn turn_off(
        &self,
        caller: &Principal,
        code: &str,
        client_address: &str,
    ) -> Result<(), TwoFactorError> {
        let mut user =
            resolve_signed_in(self.ports.users.as_ref(), &self.ports.session, caller).await?;
        if !user.is_two_factor_enabled() {
            return Err(TwoFactorError::NotEnabled);
        }
        let user_id = user.id();
        let consumed = match self.ports.checker.verify_and_consume(&user, code).await {
            Ok(consumed) => consumed,
            // Only a code that was refused counts as a failure; a store that is down does not.
            Err(TwoFactorError::CodeInvalid) => {
                self.ports.audit.record(&audit::from_address(
                    AuditEvent::new(AuditKind::TwoFactorFailure, AuditSubject::User(user_id))
                        .with_reason("disable"),
                    client_address,
                ));
                return Err(TwoFactorError::CodeInvalid);
            }
            Err(other) => return Err(other),
        };
        if consumed == Consumed::RecoveryCode {
            self.ports.audit.record(&audit::from_address(
                AuditEvent::new(AuditKind::RecoveryCodeUsed, AuditSubject::User(user_id)),
                client_address,
            ));
        }
        user.disable_two_factor(EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: self.ports.clock.now(),
        });
        let events = outbox_of(&mut user, &self.events_topic)?;
        self.ports.enrollment.disable(&user, &events).await?;
        self.ports.audit.record(&audit::from_address(
            AuditEvent::new(AuditKind::TwoFactorSuccess, AuditSubject::User(user_id))
                .with_reason("disable"),
            client_address,
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
