use shared_infrastructure::persistence::{MIGRATOR, UnitOfWork};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session,
    SessionStore as _,
};
use user_domain::user::UserRepository as _;
use user_infrastructure::persistence::sessions::revoke_on;
use user_infrastructure::persistence::{PgSessionStore, PgUserRepository};

use crate::support::{at, busy_pool, id, user};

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

/// A token whose digest is its own, since the digest is unique.
fn token_numbered(id: &str, session_id: &str, user_id: &str, number: u128) -> RefreshToken {
    let mut stored = token(id, session_id, user_id, 'a');
    stored.token_hash = format!("{number:064x}");
    stored
}

const SIGNED_IN_HASH: &str = "$2y$12$hash";

/// The user `number` with the password `SIGNED_IN_HASH` and the identifier that sessions name.
async fn stored_user(pool: &PgPool, number: u128) -> String {
    PgUserRepository::new(pool.clone())
        .save(&user(number, &format!("user{number}@example.com")))
        .await
        .unwrap();
    id(number).to_string()
}

async fn active_rows(pool: &PgPool, user_id: &str) -> (i64, i64) {
    let sessions = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let tokens = sqlx::query_scalar(
        "SELECT count(*) FROM auth_refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (sessions, tokens)
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_session_opens_only_while_the_password_is_the_one_that_was_verified(pool: PgPool) {
    let owner = stored_user(&pool, 1).await;
    let store = PgSessionStore::new(pool.clone());

    let first = store
        .open_session(
            &session("s1", &owner),
            &token("t1", "s1", &owner, 'a'),
            SIGNED_IN_HASH,
            true,
        )
        .await
        .unwrap();
    let without_the_second_factor = store
        .open_session(
            &session("s4", &owner),
            &token("t4", "s4", &owner, 'd'),
            SIGNED_IN_HASH,
            false,
        )
        .await
        .unwrap();
    assert!(!without_the_second_factor);
    sqlx::query("UPDATE users SET password = 'changed' WHERE id = $1::uuid")
        .bind(&owner)
        .execute(&pool)
        .await
        .unwrap();
    let after_change = store
        .open_session(
            &session("s2", &owner),
            &token("t2", "s2", &owner, 'b'),
            SIGNED_IN_HASH,
            true,
        )
        .await
        .unwrap();
    let unknown = store
        .open_session(
            &session("s3", "not-a-uuid"),
            &token("t3", "s3", "not-a-uuid", 'c'),
            SIGNED_IN_HASH,
            true,
        )
        .await
        .unwrap();

    assert!(first);
    assert!(!after_change);
    assert!(!unknown);
    assert!(store.find_session("s1", at(10)).await.unwrap().is_some());
    assert!(store.find_session("s2", at(10)).await.unwrap().is_none());
    assert!(
        store
            .find_refresh_token(&'b'.to_string().repeat(64), at(10))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_pending_step_is_stored_only_while_the_password_is_the_one_that_was_verified(
    pool: PgPool,
) {
    let owner = stored_user(&pool, 1).await;
    let store = PgSessionStore::new(pool.clone());
    let step = PendingTwoFactor::begin("p1".to_owned(), owner.clone(), at(0));

    let stored = store
        .save_pending_two_factor_if_password(&step, SIGNED_IN_HASH)
        .await
        .unwrap();
    let refused = store
        .save_pending_two_factor_if_password(
            &PendingTwoFactor::begin("p2".to_owned(), owner, at(0)),
            "another",
        )
        .await
        .unwrap();

    assert!(stored);
    assert!(!refused);
    assert!(
        store
            .find_pending_two_factor("p1", at(1))
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .find_pending_two_factor("p2", at(1))
            .await
            .unwrap()
            .is_none()
    );
}

/// A reset commits its new password and revokes every session in one transaction; a sign-in that
/// verified the old password opens its session in another. Whatever the order, no session that was
/// opened with the old password stays active: the sign-in is either revoked by the reset or refused.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_racing_a_sign_in_leaves_no_active_session_of_the_old_password(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const USERS: u128 = 20;
    let pool = busy_pool(options, connect).await;
    let store = PgSessionStore::new(pool.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let mut owners = Vec::new();
    for number in 1..=USERS {
        let owner = stored_user(&pool, number).await;
        owners.push(owner.clone());
        let opening = store.clone();
        let (opened, signed_in) = (owner.clone(), format!("t{number}"));
        tasks.spawn(async move {
            opening
                .open_session(
                    &session(&format!("s{number}"), &opened),
                    &token_numbered(&signed_in, &format!("s{number}"), &opened, number),
                    SIGNED_IN_HASH,
                    true,
                )
                .await
                .unwrap_or_else(|_| panic!("the sign-in of {opened} failed (deadlock?)"))
        });
        let changing = pool.clone();
        tasks.spawn(async move {
            let mut work = UnitOfWork::begin(&changing).await.unwrap();
            sqlx::query("UPDATE users SET password = 'changed' WHERE id = $1::uuid")
                .bind(&owner)
                .execute(work.connection())
                .await
                .unwrap();
            revoke_on(
                work.connection(),
                &owner,
                None,
                at(100),
                RevocationReason::PasswordChange,
            )
            .await
            .unwrap_or_else(|_| panic!("the change of {owner} failed (deadlock?)"));
            work.commit().await.unwrap();
            false
        });
    }
    tasks.join_all().await;

    for owner in owners {
        assert_eq!(active_rows(&pool, &owner).await, (0, 0), "{owner}");
    }
}

/// A sign-out of every session racing a sign-in: the session either exists and is revoked with its
/// token, or was opened after the revocation and is active with its token; never one without the
/// other, and no deadlock.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_out_of_all_sessions_racing_a_sign_in_never_splits_a_session_from_its_token(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const USERS: u128 = 20;
    let pool = busy_pool(options, connect).await;
    let store = PgSessionStore::new(pool.clone());
    let mut tasks = tokio::task::JoinSet::new();
    let mut owners = Vec::new();
    for number in 1..=USERS {
        let owner = stored_user(&pool, number).await;
        owners.push(owner.clone());
        let opening = store.clone();
        let opened = owner.clone();
        tasks.spawn(async move {
            opening
                .open_session(
                    &session(&format!("s{number}"), &opened),
                    &token_numbered(
                        &format!("t{number}"),
                        &format!("s{number}"),
                        &opened,
                        number,
                    ),
                    SIGNED_IN_HASH,
                    true,
                )
                .await
                .unwrap_or_else(|_| panic!("the sign-in of {opened} failed (deadlock?)"))
        });
        let revoking = store.clone();
        tasks.spawn(async move {
            revoking
                .revoke_by_user(&owner, None, at(100), RevocationReason::Logout)
                .await
                .unwrap_or_else(|_| panic!("the sign-out of {owner} failed (deadlock?)"));
            false
        });
    }
    tasks.join_all().await;

    for owner in owners {
        let (sessions, tokens) = active_rows(&pool, &owner).await;
        assert_eq!(
            sessions, tokens,
            "{owner}: a session is active with its token or not at all"
        );
    }
}
