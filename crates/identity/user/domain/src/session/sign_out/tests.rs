use std::time::SystemTime;

use shared_domain::{Classified as _, DomainEvent as _, ErrorClass, Uuid};

use super::{LOGOUT_REASON, SIGN_OUT_ALL_REASON, SessionRevoked, SignOutError};
use crate::session::AllSessionsRevoked;
use crate::session::{RevocationReason, SessionStoreError};

const ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";
const USER: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6c";

fn uuid(text: &str) -> Uuid {
    Uuid::parse(text).unwrap()
}

#[test]
fn the_reasons_are_the_php_texts() {
    assert_eq!(LOGOUT_REASON, RevocationReason::Logout);
    assert_eq!(SIGN_OUT_ALL_REASON.as_str(), "user_initiated");
}

#[test]
fn the_session_event_names_the_user_as_its_aggregate() {
    let event = SessionRevoked {
        event_id: uuid(ID),
        occurred_at: SystemTime::UNIX_EPOCH,
        user_id: uuid(USER),
        session_id: "session".to_owned(),
        reason: "logout",
    };

    assert_eq!(event.event_type(), "user.session.revoked");
    assert_eq!(event.event_id(), uuid(ID));
    assert_eq!(event.aggregate_id(), uuid(USER));
    assert_eq!(event.occurred_at(), SystemTime::UNIX_EPOCH);
}

#[test]
fn the_all_sessions_event_names_the_user_as_its_aggregate() {
    let event = AllSessionsRevoked {
        event_id: uuid(ID),
        occurred_at: SystemTime::UNIX_EPOCH,
        user_id: uuid(USER),
        reason: "user_initiated".to_owned(),
        revoked_count: 3,
    };

    assert_eq!(event.event_type(), "user.all_sessions_revoked");
    assert_eq!(event.event_id(), uuid(ID));
    assert_eq!(event.aggregate_id(), uuid(USER));
    assert_eq!(event.occurred_at(), SystemTime::UNIX_EPOCH);
}

#[test]
fn a_store_failure_keeps_its_class_and_an_event_failure_is_internal() {
    let store = SignOutError::Store(SessionStoreError);
    let event = SignOutError::Event("broken".into());

    assert_eq!(store.class(), ErrorClass::Transient);
    assert_eq!(event.class(), ErrorClass::Internal);
    assert_eq!(store.to_string(), "the session store failed");
    assert_eq!(
        event.to_string(),
        "the event of the sign-out could not be built"
    );
}
