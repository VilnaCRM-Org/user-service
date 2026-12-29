use std::time::SystemTime;

use super::PrivacyConsent;

#[test]
fn the_debug_text_names_neither_the_version_nor_the_moment() {
    let consent = PrivacyConsent {
        version: "2026-12-01".to_owned(),
        accepted_at: SystemTime::UNIX_EPOCH,
    };

    assert_eq!(format!("{consent:?}"), "PrivacyConsent { .. }");
}
