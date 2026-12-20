use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::session::{
    ClientContext, RefreshToken, RevocationReason, RevokedCount, Session, SessionStore as _,
};
use user_infrastructure::persistence::PgSessionStore;

use crate::support::at;

pub(crate) fn session(id: &str, user_id: &str) -> Session {
    Session::open(
        id.to_owned(),
        user_id.to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent/1.0".to_owned(),
        },
        (at(0), at(1_000)),
        true,
    )
}

pub(crate) fn token(id: &str, session_id: &str, user_id: &str, hash_char: char) -> RefreshToken {
    RefreshToken::issue(
        id.to_owned(),
        session_id.to_owned(),
        user_id.to_owned(),
        hash_char.to_string().repeat(64),
        at(1_000),
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_session_reads_back_with_every_field(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    let stored = session("s1", "u1");
    store.insert_session(&stored).await.unwrap();

    let found = store.find_session("s1", at(10)).await.unwrap().unwrap();

    assert_eq!(found, stored);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_session_that_the_reaper_has_not_removed_is_rejected_by_the_predicate(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();

    assert!(store.find_session("s1", at(1_000)).await.unwrap().is_some());
    assert!(store.find_session("s1", at(1_001)).await.unwrap().is_none());
    assert!(
        store
            .find_session("missing", at(10))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_session_is_revoked_once_and_keeps_its_first_reason(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();

    let first = store
        .revoke_session("s1", at(20), RevocationReason::UserInitiated)
        .await
        .unwrap();
    let second = store
        .revoke_session("s1", at(30), RevocationReason::PasswordReset)
        .await
        .unwrap();

    let found = store.find_session("s1", at(40)).await.unwrap().unwrap();
    assert!(first);
    assert!(!second);
    assert_eq!(found.revoked_at, Some(at(20)));
    assert_eq!(found.revoked_reason, Some(RevocationReason::UserInitiated));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_a_session_with_its_tokens_revokes_them_all(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store.insert_session(&session("s2", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s1", "u1", 'b'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t3", "s2", "u1", 'c'))
        .await
        .unwrap();

    store
        .revoke_session_and_tokens("s1", at(50), RevocationReason::SupersededRotation)
        .await
        .unwrap();

    let revoked = store.find_session("s1", at(60)).await.unwrap().unwrap();
    assert_eq!(
        revoked.revoked_reason,
        Some(RevocationReason::SupersededRotation)
    );
    for token in store.refresh_tokens_of_session("s1").await.unwrap() {
        assert_eq!(token.revoked_at, Some(at(50)));
        assert_eq!(
            token.revoked_reason,
            Some(RevocationReason::SupersededRotation)
        );
    }
    let other = store.find_session("s2", at(60)).await.unwrap().unwrap();
    assert!(!other.is_revoked());
    let kept = store.refresh_tokens_of_session("s2").await.unwrap();
    assert!(kept.iter().all(|token| !token.is_revoked()));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_by_user_revokes_every_active_session_and_token_and_records_the_reason(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    for (id, user) in [("s1", "u1"), ("s2", "u1"), ("s3", "u1"), ("s4", "u2")] {
        store.insert_session(&session(id, user)).await.unwrap();
    }
    store
        .revoke_session("s3", at(5), RevocationReason::UserInitiated)
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s2", "u1", 'b'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t3", "s3", "u1", 'c'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t4", "s4", "u2", 'd'))
        .await
        .unwrap();

    let count = store
        .revoke_by_user("u1", None, at(70), RevocationReason::PasswordReset)
        .await
        .unwrap();

    assert_eq!(
        count,
        RevokedCount {
            sessions: 2,
            refresh_tokens: 3
        }
    );
    let first = store.find_session("s1", at(80)).await.unwrap().unwrap();
    assert_eq!(first.revoked_reason, Some(RevocationReason::PasswordReset));
    let already_revoked = store.find_session("s3", at(80)).await.unwrap().unwrap();
    assert_eq!(
        already_revoked.revoked_reason,
        Some(RevocationReason::UserInitiated)
    );
    let third = store.refresh_tokens_of_session("s3").await.unwrap();
    assert_eq!(
        third[0].revoked_reason,
        Some(RevocationReason::PasswordReset)
    );
    let stranger = store.find_session("s4", at(80)).await.unwrap().unwrap();
    assert!(!stranger.is_revoked());
    let stranger_tokens = store.refresh_tokens_of_session("s4").await.unwrap();
    assert!(!stranger_tokens[0].is_revoked());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_the_other_sessions_of_a_user_spares_the_current_one(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store.insert_session(&session("s2", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s2", "u1", 'b'))
        .await
        .unwrap();

    let count = store
        .revoke_by_user("u1", Some("s1"), at(70), RevocationReason::TwoFactorEnabled)
        .await
        .unwrap();

    assert_eq!(
        count,
        RevokedCount {
            sessions: 1,
            refresh_tokens: 1
        }
    );
    let current = store.find_session("s1", at(80)).await.unwrap().unwrap();
    assert!(!current.is_revoked());
    assert!(!store.refresh_tokens_of_session("s1").await.unwrap()[0].is_revoked());
    let other = store.find_session("s2", at(80)).await.unwrap().unwrap();
    assert_eq!(
        other.revoked_reason,
        Some(RevocationReason::TwoFactorEnabled)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_stored_revocation_reason_that_the_model_refuses_is_a_store_error(pool: PgPool) {
    let store = PgSessionStore::new(pool.clone());
    store.insert_session(&session("s1", "u1")).await.unwrap();
    sqlx::query("UPDATE auth_sessions SET revoked_reason = 'bogus', revoked_at = now()")
        .execute(&pool)
        .await
        .unwrap();

    let found = store.find_session("s1", at(10)).await;

    assert!(found.is_err());
}

/// The tokens that a revocation by user reaches by either of its two keys: the session of the
/// user (a token whose own `user_id` is gone), or its own `user_id` (a token whose session is gone
/// or belongs to the spared session). A token of another user stays, and a revoked one keeps its
/// first reason.
#[sqlx::test(migrator = "MIGRATOR")]
async fn revoking_by_user_reaches_a_token_by_its_session_or_by_its_own_user(pool: PgPool) {
    let store = PgSessionStore::new(pool.clone());
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store.insert_session(&session("s2", "u2")).await.unwrap();
    for (id, session_id, user, hash) in [
        ("by-session", "s1", "u1", 'a'),
        ("by-user", "gone", "u1", 'b'),
        ("other", "s2", "u2", 'c'),
        ("done", "s1", "u1", 'd'),
    ] {
        store
            .insert_refresh_token(&token(id, session_id, user, hash))
            .await
            .unwrap();
    }
    sqlx::query("UPDATE auth_refresh_tokens SET user_id = NULL WHERE id = 'by-session'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE auth_refresh_tokens SET revoked_at = now(), revoked_reason = 'logout' WHERE id = 'done'")
        .execute(&pool)
        .await
        .unwrap();

    let count = store
        .revoke_by_user("u1", None, at(70), RevocationReason::PasswordReset)
        .await
        .unwrap();

    let revoked: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, revoked_reason FROM auth_refresh_tokens ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(count.refresh_tokens, 2);
    assert_eq!(
        revoked,
        vec![
            ("by-session".to_owned(), Some("password_reset".to_owned())),
            ("by-user".to_owned(), Some("password_reset".to_owned())),
            ("done".to_owned(), Some("logout".to_owned())),
            ("other".to_owned(), None),
        ]
    );
}
