use shared_domain::{Classified as _, ErrorClass};

use super::{RevokedCount, SessionStoreError};

#[test]
fn an_unavailable_store_is_transient() {
    assert_eq!(SessionStoreError.class(), ErrorClass::Transient);
    assert_eq!(
        SessionStoreError.to_string(),
        "the session store is unavailable"
    );
}

#[test]
fn nothing_is_revoked_by_default() {
    assert_eq!(
        RevokedCount::default(),
        RevokedCount {
            sessions: 0,
            refresh_tokens: 0
        }
    );
}
