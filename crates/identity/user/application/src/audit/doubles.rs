//! What a test expects of the audit line of a refused change.

use shared_domain::{AuditKind, AuditSubject};

use crate::command::sign_in::doubles::RecordedAudit;

/// `audit` holds one line: a change of a known user was refused for `reason`.
pub(crate) fn assert_refused(audit: &RecordedAudit, reason: &'static str) {
    let lines: Vec<_> = audit
        .events()
        .iter()
        .map(|event| {
            let user = matches!(event.subject, AuditSubject::User(_));
            (event.kind, user, event.reason)
        })
        .collect();
    let expected = (AuditKind::AccountChangeRefused, true, Some(reason));
    assert_eq!(lines, [expected]);
}
