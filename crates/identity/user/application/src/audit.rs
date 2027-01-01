//! Helpers of the `auth_audit` channel that the commands of this context share.
//!
//! An event names its kind, subject, session, client address and a fixed reason, and nothing
//! else; the address is the only field that comes from the request, so it is the only one that
//! needs care: a text that is not an IP address is dropped instead of being written.

use shared_domain::{AuditEvent, AuditKind, AuditLog, AuditSubject, Uuid};

/// `event` with the client address `address`, when `address` is one.
///
/// A client whose address is unknown, or is not an IP address, leaves the event without one.
pub(crate) fn from_address(event: AuditEvent, address: &str) -> AuditEvent {
    match address.parse() {
        Ok(address) => event.with_client_ip(address),
        Err(_not_an_address) => event,
    }
}

/// Writes the line of a refused account change, when `reason` says that it was refused because
/// the caller, who calls from `client_address`, may not make it; a failure of another kind writes
/// nothing.
pub(crate) fn refused_change(
    audit: &dyn AuditLog,
    user_id: Option<&str>,
    session_id: Option<&str>,
    client_address: &str,
    reason: Option<&'static str>,
) {
    let Some(reason) = reason else {
        return;
    };
    let subject = user_id
        .and_then(|id| Uuid::parse(id).ok())
        .map_or(AuditSubject::Anonymous, AuditSubject::User);
    let event = AuditEvent::new(AuditKind::AccountChangeRefused, subject).with_reason(reason);
    let event = match session_id.and_then(|id| Uuid::parse(id).ok()) {
        Some(session) => event.with_session(session),
        None => event,
    };
    audit.record(&from_address(event, client_address));
}

#[cfg(test)]
pub(crate) mod doubles;
#[cfg(test)]
mod tests;
