//! Settles a presented e-mail change token (`ConfirmEmailChangeCommandHandler` and
//! `CancelEmailChangeCommandHandler`).
//!
//! The confirmation replaces the address, confirms the account, revokes every session and refresh
//! token of the user with the reason `email_change` (the call is public and has no session of its
//! own, so none is kept: the address is a recovery identifier and an attacker may hold a session),
//! and tells the old address that the account moved. The cancellation drops the pending address
//! and nothing else. An expired request and an address that another account took in the meantime
//! drop the pending address too, and that outcome is committed before the error is answered.

use std::sync::Arc;

use shared_application::outbox::user_event_message;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{
    AggregateRoot as _, AuditEvent, AuditKind, AuditLog, AuditSubject, Clock, UuidGenerator,
};
use user_domain::credential::TokenHash;
use user_domain::email_change::{
    Applied, Claim, EmailChangeStore, EventsFailed, RequestKind, Settlement, Writes,
};
use user_domain::session::RevocationReason;
use user_domain::user::{AllSessionsRevoked, EventContext};

use super::{Addresses, EmailChangeTokenError, completed_intent, unwritable};
use crate::audit;
use crate::command::update_user::event_data;

/// What the settlement needs from the outside.
#[derive(Debug, Clone)]
pub struct SettlePorts {
    /// Takes the request of the token and writes the outcome.
    pub store: Arc<dyn EmailChangeStore>,
    /// Digests the presented token.
    pub token_hash: Arc<dyn TokenHash>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// The identifier of the events.
    pub ids: Arc<dyn UuidGenerator>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The topic of the events of the users.
    pub events_topic: String,
}

/// Settles the tokens of the e-mail change requests.
#[derive(Debug, Clone)]
pub struct EmailChangeSettler {
    ports: SettlePorts,
}

impl EmailChangeSettler {
    /// The settler over `ports`.
    #[must_use]
    pub const fn new(ports: SettlePorts) -> Self {
        Self { ports }
    }

    /// Settles `token` as the token of `kind`. The audit line of a confirmation names
    /// `client_address`, the client that presents the token; a cancellation writes none.
    ///
    /// # Errors
    ///
    /// [`EmailChangeTokenError`]: the token is unknown, expired, superseded or its address is
    /// taken, or the store failed.
    pub async fn settle(
        &self,
        kind: RequestKind,
        token: &str,
        client_address: &str,
    ) -> Result<(), EmailChangeTokenError> {
        let now = self.ports.clock.now();
        let context = EventContext {
            event_id: self.ports.ids.generate(),
            occurred_at: now,
        };
        let token_hash = self.ports.token_hash.digest(token);
        let topic = self.ports.events_topic.as_str();
        let writes = |applied: Applied<'_>| writes_of(applied, topic, context);
        let claim = Claim {
            kind,
            token_hash: &token_hash,
            now,
            context,
        };
        let settlement = self
            .ports
            .store
            .settle(&claim, &writes)
            .await
            .map_err(EmailChangeTokenError::Store)?;
        match settlement {
            Settlement::NotFound => Err(EmailChangeTokenError::TokenNotFound),
            Settlement::Superseded => Err(EmailChangeTokenError::Superseded),
            Settlement::Expired => Err(EmailChangeTokenError::TokenExpired),
            Settlement::Taken => Err(EmailChangeTokenError::DuplicateEmail),
            Settlement::Cancelled => Ok(()),
            Settlement::Confirmed(user_id) => {
                self.ports.audit.record(&audit::from_address(
                    AuditEvent::new(AuditKind::SessionRevoked, AuditSubject::User(user_id))
                        .with_reason(RevocationReason::EmailChange.as_str()),
                    client_address,
                ));
                Ok(())
            }
        }
    }
}

/// The events and the mails of an applied token.
///
/// A confirmation records `EmailChanged` and `UserUpdated` (with the previous address) and says
/// how many sessions it revoked; a cancellation records `UserUpdated` without a previous address.
fn writes_of(
    applied: Applied<'_>,
    topic: &str,
    context: EventContext,
) -> Result<Writes, EventsFailed> {
    let Applied {
        kind,
        user,
        previous_email,
        revoked,
    } = applied;
    let confirmed = kind == RequestKind::Confirm;
    user.record_user_updated(confirmed.then(|| previous_email.to_owned()), false, context);
    let mut outbox = Vec::new();
    for event in user.pull_domain_events() {
        outbox.push(
            user_event_message(topic, event.as_ref(), &event_data(event.as_ref()))
                .map_err(unwritable)?,
        );
    }
    let mut mails = Vec::new();
    if confirmed {
        outbox.push(revocation(topic, user.id(), context, revoked.sessions)?);
        mails.push(completed_intent(
            context.event_id,
            Addresses {
                old: previous_email,
                new: user.email(),
            },
        ));
    }
    Ok(Writes { outbox, mails })
}

fn revocation(
    topic: &str,
    user_id: shared_domain::Uuid,
    context: EventContext,
    sessions: u64,
) -> Result<OutboxMessage, EventsFailed> {
    let event = AllSessionsRevoked {
        event_id: context.event_id,
        occurred_at: context.occurred_at,
        user_id,
        reason: RevocationReason::EmailChange.as_str().to_owned(),
        revoked_count: sessions,
    };
    let data = serde_json::json!({
        "userId": user_id.to_string(),
        "reason": event.reason,
        "revokedCount": event.revoked_count,
    });
    user_event_message(topic, &event, &data).map_err(unwritable)
}

#[cfg(test)]
mod tests;
