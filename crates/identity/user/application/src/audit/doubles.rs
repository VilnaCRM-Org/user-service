//! What a test expects of the audit line of a refused change.

use shared_domain::{AuditKind, AuditSubject};

use crate::command::sign_in::doubles::RecordedAudit;
use crate::command::two_factor::doubles::CLIENT;

/// `audit` holds one line: a change of a known user, who calls from [`CLIENT`], was refused for
/// `reason`.
pub(crate) fn assert_refused(audit: &RecordedAudit, reason: &'static str) {
    let lines: Vec<_> = audit
        .events()
        .iter()
        .map(|event| {
            let user = matches!(event.subject, AuditSubject::User(_));
            (event.kind, user, event.reason, event.client_ip)
        })
        .collect();
    let client = Some(CLIENT.parse().unwrap());
    let expected = (AuditKind::AccountChangeRefused, true, Some(reason), client);
    assert_eq!(lines, [expected]);
}
