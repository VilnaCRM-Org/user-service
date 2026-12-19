//! Helpers of the `auth_audit` channel that the commands of this context share.
//!
//! An event names its kind, subject, session, client address and a fixed reason, and nothing
//! else; the address is the only field that comes from the request, so it is the only one that
//! needs care: a text that is not an IP address is dropped instead of being written.

use shared_domain::AuditEvent;

/// `event` with the client address `address`, when `address` is one.
///
/// A client whose address is unknown, or is not an IP address, leaves the event without one.
pub(crate) fn from_address(event: AuditEvent, address: &str) -> AuditEvent {
    match address.parse() {
        Ok(address) => event.with_client_ip(address),
        Err(_not_an_address) => event,
    }
}

#[cfg(test)]
mod tests;
