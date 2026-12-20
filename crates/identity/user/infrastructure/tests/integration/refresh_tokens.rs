use std::time::Duration;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::session::{
    GRACE_WINDOW, RefreshToken, RevocationReason, RotationOutcome, SessionStore as _,
};
use user_infrastructure::persistence::PgSessionStore;

use crate::sessions::{session, token};
use crate::support::{WRITERS, at, busy_pool};

fn hash(character: char) -> String {
    character.to_string().repeat(64)
}

fn winners(results: Vec<Result<bool, user_domain::session::SessionStoreError>>) -> usize {
    results
        .into_iter()
        .filter(|result| *result.as_ref().unwrap())
        .count()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_reads_back_by_its_hash_with_every_field(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    let stored = token("t1", "s1", "u1", 'a');
    store.insert_refresh_token(&stored).await.unwrap();

    let found = store
        .find_refresh_token(&hash('a'), at(10))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(found, stored);
    assert!(
        store
            .find_refresh_token(&hash('b'), at(10))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_hash_longer_than_the_stored_one_matches_nothing_even_when_it_starts_with_it(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    // 65 characters whose first 64 are the stored hash: an explicit `::char(64)` cast would
    // truncate it and match.
    let overlong = format!("{}b", hash('a'));
    let window_started_at = at(0);

    assert!(
        store
            .find_refresh_token(&overlong, at(10))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !store
            .mark_rotated_if_active(&overlong, at(10))
            .await
            .unwrap()
    );
    assert!(
        store
            .mark_rotated_if_active(&hash('a'), at(10))
            .await
            .unwrap()
    );
    assert!(
        !store
            .mark_grace_used_if_eligible(&overlong, window_started_at, at(20))
            .await
            .unwrap()
    );
    assert!(
        store
            .mark_grace_used_if_eligible(&hash('a'), window_started_at, at(20))
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_that_the_reaper_has_not_removed_is_rejected_by_the_predicate(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();

    assert!(
        store
            .find_refresh_token(&hash('a'), at(1_000))
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .find_refresh_token(&hash('a'), at(1_001))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !store
            .mark_rotated_if_active(&hash('a'), at(1_000))
            .await
            .unwrap()
    );
    assert!(
        !store
            .mark_rotated_if_active(&hash('a'), at(1_001))
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_rotations_of_one_token_exactly_one_wins(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move { store.mark_rotated_if_active(&hash('a'), at(100)).await });
    }
    let results = tasks.join_all().await;

    assert_eq!(winners(results), 1);
    let rotated = store
        .find_refresh_token(&hash('a'), at(100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rotated.rotated_at, Some(at(100)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_revoked_token_cannot_be_rotated(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .revoke_session_and_tokens("s1", at(5), RevocationReason::UserInitiated)
        .await
        .unwrap();

    assert!(
        !store
            .mark_rotated_if_active(&hash('a'), at(10))
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_use_inside_the_grace_window_is_allowed_once_across_parallel_callers(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    assert!(
        store
            .mark_rotated_if_active(&hash('a'), at(100))
            .await
            .unwrap()
    );
    let window_started_at = at(130).checked_sub(GRACE_WINDOW).unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move {
            store
                .mark_grace_used_if_eligible(&hash('a'), window_started_at, at(130))
                .await
        });
    }
    let results = tasks.join_all().await;

    assert_eq!(winners(results), 1);
    let used = store
        .find_refresh_token(&hash('a'), at(130))
        .await
        .unwrap()
        .unwrap();
    assert!(used.grace_used);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_grace_guard_refuses_a_token_rotated_before_the_window_or_never_rotated(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s1", "u1", 'b'))
        .await
        .unwrap();
    store
        .mark_rotated_if_active(&hash('a'), at(100))
        .await
        .unwrap();
    let window_started_at = at(200).checked_sub(GRACE_WINDOW).unwrap();

    let late = store
        .mark_grace_used_if_eligible(&hash('a'), window_started_at, at(200))
        .await
        .unwrap();
    let unrotated = store
        .mark_grace_used_if_eligible(&hash('b'), window_started_at, at(200))
        .await
        .unwrap();

    assert!(!late);
    assert!(!unrotated);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_supersedes_each_old_token_is_superseded_exactly_once(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s1", "u1", 'b'))
        .await
        .unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for writer in 0..WRITERS {
        let store = store.clone();
        let when = at(u64::try_from(writer).unwrap());
        tasks.spawn(async move { store.supersede_active("s1", "t2", when).await });
    }
    let results = tasks.join_all().await;

    let counts: Vec<u64> = results.into_iter().map(Result::unwrap).collect();
    assert_eq!(counts.iter().filter(|count| **count == 1).count(), 1);
    assert_eq!(counts.iter().sum::<u64>(), 1);
    let tokens = store.refresh_tokens_of_session("s1").await.unwrap();
    let old = tokens.iter().find(|token| token.id == "t1").unwrap();
    assert!(old.is_rotated());
    assert!(old.grace_used);
    assert!(
        !tokens
            .iter()
            .find(|token| token.id == "t2")
            .unwrap()
            .is_rotated()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn superseding_leaves_only_the_new_token_active_and_the_old_ones_are_theft_when_presented(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s1", "u1", 'b'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t3", "s1", "u1", 'c'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t9", "s9", "u9", 'd'))
        .await
        .unwrap();

    let superseded = store.supersede_active("s1", "t3", at(300)).await.unwrap();

    assert_eq!(superseded, 2);
    let tokens = store.refresh_tokens_of_session("s1").await.unwrap();
    let old = tokens.iter().find(|token| token.id == "t1").unwrap();
    assert_eq!(old.rotated_at, Some(at(300)));
    assert!(old.grace_used);
    let newest = tokens.iter().find(|token| token.id == "t3").unwrap();
    assert!(!newest.is_rotated());
    assert!(
        !store
            .find_refresh_token(&hash('d'), at(300))
            .await
            .unwrap()
            .unwrap()
            .is_rotated()
    );
    assert_eq!(
        old.assess(&tokens, at(310), GRACE_WINDOW),
        RotationOutcome::Theft(RevocationReason::DoubleGraceUse)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_superseded_token_that_is_presented_revokes_the_session_and_every_token(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .insert_refresh_token(&token("t2", "s1", "u1", 'b'))
        .await
        .unwrap();
    store
        .mark_rotated_if_active(&hash('a'), at(100))
        .await
        .unwrap();
    store
        .mark_rotated_if_active(&hash('b'), at(105))
        .await
        .unwrap();
    let presented = store
        .find_refresh_token(&hash('a'), at(110))
        .await
        .unwrap()
        .unwrap();
    let siblings = store.refresh_tokens_of_session("s1").await.unwrap();

    let outcome = presented.assess(&siblings, at(110), Duration::from_secs(60));
    assert_eq!(
        outcome,
        RotationOutcome::Theft(RevocationReason::SupersededRotation)
    );
    store
        .revoke_session_and_tokens("s1", at(110), RevocationReason::SupersededRotation)
        .await
        .unwrap();

    let session = store.find_session("s1", at(111)).await.unwrap().unwrap();
    assert!(session.is_revoked());
    assert!(
        store
            .refresh_tokens_of_session("s1")
            .await
            .unwrap()
            .iter()
            .all(RefreshToken::is_revoked)
    );
}
