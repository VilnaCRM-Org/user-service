use std::time::{Duration, SystemTime};

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, Session, SessionStore as _,
    SessionStoreError,
};

use super::PgSessionStore;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

/// A pool whose database is not there: every statement fails.
fn unreachable_pool() -> PgPool {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap()
}

#[tokio::test]
async fn every_operation_reports_a_failed_database_as_the_store_error() {
    let store = PgSessionStore::new(unreachable_pool());
    let session = Session::open(
        "s".to_owned(),
        "u".to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent".to_owned(),
        },
        (at(1), at(100)),
        false,
    );
    let token = RefreshToken::issue(
        "t".to_owned(),
        "s".to_owned(),
        "u".to_owned(),
        "a".repeat(64),
        at(100),
    );
    let pending = PendingTwoFactor::begin("p".to_owned(), "u".to_owned(), at(1));
    let reason = RevocationReason::UserInitiated;
    let hash = "a".repeat(64);

    assert_eq!(store.insert_session(&session).await, Err(SessionStoreError));
    assert_eq!(store.find_session("s", at(2)).await, Err(SessionStoreError));
    assert_eq!(
        store.revoke_session("s", at(2), reason).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.revoke_session_and_tokens("s", at(2), reason).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.revoke_by_user("u", Some("s"), at(2), reason).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.insert_refresh_token(&token).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.find_refresh_token(&hash, at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.find_refresh_token_with_session(&hash, at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.rotate_refresh_token(&hash, &token, at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.refresh_tokens_of_session("s").await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.mark_rotated_if_active(&hash, at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.mark_grace_used_if_eligible(&hash, at(1), at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.supersede_active("s", "t", at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store
            .reuse_refresh_token_in_grace(&hash, at(1), &token, at(2))
            .await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.open_session(&session, &token, "hash", false).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store
            .save_pending_two_factor_if_password(&pending, "hash")
            .await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.save_pending_two_factor(&pending).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.find_pending_two_factor("p", at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.consume_pending_two_factor("p", at(2)).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.reserve_pending_attempt("p", at(2), 5).await,
        Err(SessionStoreError)
    );
    assert_eq!(
        store.delete_pending_two_factor("p").await,
        Err(SessionStoreError)
    );
}
