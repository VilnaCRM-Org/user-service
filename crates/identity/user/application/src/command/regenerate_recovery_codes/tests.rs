use std::time::Duration;

use crate::audit::doubles::assert_refused;
use test_support::users::InMemoryUsers;

use super::SUDO_MODE_TTL;
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CLIENT, FoundSession, MemoryStore, Parts, PrefixHasher, USER_ID, caller, session_aged,
};
use user_domain::access_token::Principal;

fn parts_with_session(age: Option<Duration>) -> Parts {
    Parts {
        sessions: FoundSession {
            session: age.map(session_aged),
            failing: false,
        },
        ..Parts::enabled()
    }
}

#[tokio::test]
async fn a_recent_session_replaces_the_codes_with_eight_new_ones() {
    let rig = parts_with_session(Some(Duration::from_secs(10))).rig();
    rig.store.put("old", "ZZZZ-0000", false);

    let codes = rig.regenerate.regenerate(&caller(), CLIENT).await.unwrap();

    assert_eq!(codes.len(), 8);
    let stored = rig.store.stored();
    assert_eq!(stored.len(), 8);
    assert!(
        stored
            .iter()
            .all(|row| row.id != "old" && row.user_id == USER_ID)
    );
    for (plain, row) in codes.iter().zip(&stored) {
        assert_eq!(row.code_hash, format!("hash:{plain}"));
    }
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_session_at_the_edge_of_the_window_is_still_recent() {
    let rig = parts_with_session(Some(SUDO_MODE_TTL)).rig();

    assert!(rig.regenerate.regenerate(&caller(), CLIENT).await.is_ok());
}

#[tokio::test]
async fn an_older_session_must_sign_in_again() {
    let rig = parts_with_session(Some(SUDO_MODE_TTL + Duration::from_secs(1))).rig();
    rig.store.put("old", "ZZZZ-0000", false);

    let result = rig.regenerate.regenerate(&caller(), CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
    assert_eq!(rig.store.stored()[0].id, "old");
    assert_refused(&rig.audit, "reauthentication_required");
}

#[tokio::test]
async fn an_unknown_session_must_sign_in_again() {
    let rig = parts_with_session(None).rig();

    let result = rig.regenerate.regenerate(&caller(), CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
}

#[tokio::test]
async fn a_token_without_a_session_must_sign_in_again() {
    let rig = parts_with_session(Some(Duration::from_secs(10))).rig();
    let sessionless = Principal::new(USER_ID.to_owned(), None, vec!["ROLE_USER".to_owned()]);

    let result = rig.regenerate.regenerate(&sessionless, CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
}

#[tokio::test]
async fn an_account_without_two_factor_authentication_is_forbidden() {
    let rig = Parts::started().rig();

    let result = rig.regenerate.regenerate(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::NotEnabled)));
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::enabled()
    }
    .rig();

    let result = rig.regenerate.regenerate(&caller(), CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}

#[tokio::test]
async fn a_failing_session_store_hasher_or_code_store_fails_the_use_case() {
    let sessions = Parts {
        sessions: FoundSession {
            session: None,
            failing: true,
        },
        ..Parts::enabled()
    };
    let hasher = Parts {
        hasher: PrefixHasher {
            failing: true,
            ..PrefixHasher::default()
        },
        ..parts_with_session(Some(Duration::from_secs(10)))
    };
    let store = Parts {
        store: MemoryStore {
            failing: true,
            ..MemoryStore::default()
        },
        ..parts_with_session(Some(Duration::from_secs(10)))
    };

    for parts in [sessions, hasher, store] {
        let result = parts.rig().regenerate.regenerate(&caller(), CLIENT).await;
        assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    }
}
