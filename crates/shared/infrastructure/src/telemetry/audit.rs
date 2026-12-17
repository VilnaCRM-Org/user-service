//! The `auth_audit` channel: one JSON line per event, with the allow-listed fields only.

use sha2::{Digest as _, Sha256};
use shared_domain::{AuditEvent, AuditLog, AuditSubject, NormalizedEmail};

/// Target of the events of the channel; the log format marks them with `channel`.
pub const AUDIT_TARGET: &str = "auth_audit";

/// Writes audit events through `tracing` under [`AUDIT_TARGET`].
#[derive(Debug, Clone)]
pub struct TracingAuditLog {
    salt: String,
}

impl TracingAuditLog {
    /// A channel whose hashes of unknown accounts are salted with `salt`.
    #[must_use]
    pub fn new(salt: &str) -> Self {
        Self {
            salt: salt.to_owned(),
        }
    }

    /// The salted SHA-256 of an e-mail, in lower-case hexadecimal: `sha256(salt ":" email)`.
    #[must_use]
    pub fn account_hash(&self, email: &NormalizedEmail) -> String {
        let digest = Sha256::new_with_prefix(self.salt.as_bytes())
            .chain_update(b":")
            .chain_update(email.as_str().as_bytes())
            .finalize();
        digest
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 0x0f])
            .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
            .collect()
    }

    fn subject_fields(&self, subject: &AuditSubject) -> (Option<String>, Option<String>) {
        match subject {
            AuditSubject::User(id) => (Some(id.to_string()), None),
            AuditSubject::UnknownAccount(email) => (None, Some(self.account_hash(email))),
            AuditSubject::Anonymous => (None, None),
        }
    }
}

impl AuditLog for TracingAuditLog {
    fn record(&self, event: &AuditEvent) {
        let (user_id, account_ref) = self.subject_fields(&event.subject);
        let session_id = event.session_id.map(|id| id.to_string());
        let client_ip = event.client_ip.map(|address| address.to_string());
        tracing::info!(
            target: "auth_audit",
            event = event.kind.name(),
            user_id,
            account_ref,
            session_id,
            client_ip,
            reason = event.reason,
        );
    }
}

#[cfg(test)]
mod tests;
