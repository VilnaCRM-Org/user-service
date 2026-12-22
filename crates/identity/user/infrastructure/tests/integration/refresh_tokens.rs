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

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_reads_back_with_its_session_in_one_statement(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    // The session outlives the token (which ends at 1000), so at 1001 only the token has expired.
    let mut stored_session = session("s1", "u1");
    stored_session.expires_at = at(2_000);
    let stored_token = token("t1", "s1", "u1", 'a');
    store.insert_session(&stored_session).await.unwrap();
    store.insert_refresh_token(&stored_token).await.unwrap();
    store
        .insert_refresh_token(&token("t2", "gone", "u1", 'b'))
        .await
        .unwrap();

    let found = store
        .find_refresh_token_with_session(&hash('a'), at(10))
        .await
        .unwrap();
    let orphan = store
        .find_refresh_token_with_session(&hash('b'), at(10))
        .await
        .unwrap();
    let unknown = store
        .find_refresh_token_with_session(&hash('c'), at(10))
        .await
        .unwrap();
    let late = store
        .find_refresh_token_with_session(&hash('a'), at(1_001))
        .await
        .unwrap();

    assert_eq!(found, Some((stored_token, stored_session)));
    assert!(orphan.is_none(), "a token without a session is not found");
    assert!(unknown.is_none());
    assert!(late.is_none(), "an expired token is not found");
    assert!(
        store.find_session("s1", at(1_001)).await.unwrap().is_some(),
        "the session is still live then, so the token's own expiry decided"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_rotation_stores_the_successor_and_supersedes_the_other_tokens(pool: PgPool) {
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
        .insert_refresh_token(&token("t9", "other", "u2", 'z'))
        .await
        .unwrap();
    let successor = token("t3", "s1", "u1", 'c');

    let won = store
        .rotate_refresh_token(&hash('a'), &successor, at(100))
        .await
        .unwrap();

    assert!(won);
    let old = store
        .find_refresh_token(&hash('a'), at(100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(old.rotated_at, Some(at(100)));
    assert!(!old.grace_used, "the presented token keeps its one reuse");
    let sibling = store
        .find_refresh_token(&hash('b'), at(100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sibling.rotated_at, Some(at(100)));
    assert!(sibling.grace_used, "a sibling is superseded");
    assert_eq!(
        store.find_refresh_token(&hash('c'), at(100)).await.unwrap(),
        Some(successor)
    );
    let unrelated = store
        .find_refresh_token(&hash('z'), at(100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unrelated.rotated_at, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_rotation_that_loses_stores_nothing(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    store
        .mark_rotated_if_active(&hash('a'), at(50))
        .await
        .unwrap();

    let won = store
        .rotate_refresh_token(&hash('a'), &token("t3", "s1", "u1", 'c'), at(100))
        .await
        .unwrap();

    assert!(!won);
    assert!(
        store
            .find_refresh_token(&hash('c'), at(100))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_rotations_of_one_token_exactly_one_stores_a_successor(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for index in 0..WRITERS {
        let store = store.clone();
        let id = format!("n{index}");
        let digit = char::from_digit(u32::try_from(index).unwrap() % 10, 10).unwrap();
        let successor = token(&id, "s1", "u1", digit);
        tasks.spawn(async move {
            store
                .rotate_refresh_token(&hash('a'), &successor, at(100))
                .await
        });
    }
    let results = tasks.join_all().await;

    assert_eq!(winners(results), 1);
    let stored = store.refresh_tokens_of_session("s1").await.unwrap();
    assert_eq!(stored.len(), 2, "the old token and the one successor");
}

/// A token of the session `session` whose hash is `number` in hexadecimal.
fn numbered(id: &str, session: &str, number: usize) -> RefreshToken {
    let mut stored = token(id, session, "u1", 'a');
    stored.token_hash = format!("{number:064x}");
    stored
}

/// The number of a token: four per session, `slot` 0 and 1 are the active tokens and 2 and 3 their
/// successors.
fn number_of(session_index: usize, slot: usize) -> usize {
    session_index.saturating_mul(4).saturating_add(slot)
}

/// Two active tokens of one session are what a grace-period reuse leaves behind. Rotating both at
/// once used to lock each own token and then wait for the sibling in the supersede, which
/// PostgreSQL ends with a deadlock error (40P01) for one of them.
#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_rotations_of_two_active_tokens_of_one_session_never_deadlock(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const SESSIONS: usize = 20;
    const ROUNDS: usize = 10;
    let store = PgSessionStore::new(busy_pool(options, connect).await);

    for round in 0..ROUNDS {
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..SESSIONS {
            let session_id = format!("s{round}-{index}");
            let session = session_id.clone();
            let session_index = round.saturating_mul(SESSIONS).saturating_add(index);
            store
                .insert_session(&crate::sessions::session(&session_id, "u1"))
                .await
                .unwrap();
            // Both tokens exist before either rotation starts.
            let olds: Vec<RefreshToken> = [0, 1]
                .into_iter()
                .map(|slot| {
                    numbered(
                        &format!("{session}-old{slot}"),
                        &session,
                        number_of(session_index, slot),
                    )
                })
                .collect();
            for old in &olds {
                store.insert_refresh_token(old).await.unwrap();
            }
            for (slot, old) in olds.into_iter().enumerate() {
                let store = store.clone();
                let successor = numbered(
                    &format!("{session}-new{slot}"),
                    &session,
                    number_of(session_index, slot.saturating_add(2)),
                );
                let session = session.clone();
                tasks.spawn(async move {
                    let won = store
                        .rotate_refresh_token(&old.token_hash, &successor, at(100))
                        .await;
                    (session, won)
                });
            }
        }
        let mut wins = std::collections::BTreeMap::<String, usize>::new();
        for (session, won) in tasks.join_all().await {
            let won = won.unwrap_or_else(|_| panic!("a rotation of {session} failed (deadlock?)"));
            let counted = wins.entry(session).or_default();
            *counted = counted.saturating_add(usize::from(won));
        }
        for (session, won) in wins {
            assert_eq!(won, 1, "exactly one rotation of {session} wins");
            let stored = store.refresh_tokens_of_session(&session).await.unwrap();
            let active = stored
                .iter()
                .filter(|stored| stored.rotated_at.is_none() && stored.revoked_at.is_none())
                .count();
            assert_eq!(
                stored.len(),
                3,
                "{session}: two old tokens and one successor"
            );
            assert_eq!(active, 1, "{session}: exactly one active successor");
        }
    }
}

/// What a revocation that races a rotation must leave: the session revoked, no token of it active
/// and, when the rotation lost to the revocation, no successor stored.
async fn assert_revoked_whatever_the_rotation_did(
    store: &PgSessionStore,
    session_id: &str,
    rotation_won: bool,
) {
    let stored_session = store
        .find_session(session_id, at(100))
        .await
        .unwrap()
        .unwrap();
    assert!(
        stored_session.revoked_at.is_some(),
        "{session_id}: the session is revoked"
    );
    let stored = store.refresh_tokens_of_session(session_id).await.unwrap();
    assert!(
        stored
            .iter()
            .all(|stored| stored.revoked_at.is_some() || stored.rotated_at.is_some()),
        "{session_id}: no token stays active after the revocation"
    );
    let expected = if rotation_won { 2 } else { 1 };
    assert_eq!(
        stored.len(),
        expected,
        "{session_id}: a successor is stored only when the rotation won"
    );
}

/// A sign-out of one session and a refresh of the same session used to take the rows in opposite
/// orders (the tokens, then the session, against the session, then the tokens), which PostgreSQL
/// ends with a deadlock error (40P01) for one of them.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_out_racing_a_rotation_of_the_same_session_never_deadlocks(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const SESSIONS: usize = 20;
    const ROUNDS: usize = 10;
    let store = PgSessionStore::new(busy_pool(options, connect).await);

    for round in 0..ROUNDS {
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..SESSIONS {
            let session_id = format!("s{round}-{index}");
            let session_index = round.saturating_mul(SESSIONS).saturating_add(index);
            store
                .insert_session(&session(&session_id, "u1"))
                .await
                .unwrap();
            let old = numbered(
                &format!("{session_id}-old"),
                &session_id,
                number_of(session_index, 0),
            );
            store.insert_refresh_token(&old).await.unwrap();
            let successor = numbered(
                &format!("{session_id}-new"),
                &session_id,
                number_of(session_index, 2),
            );
            let rotating = store.clone();
            let rotating_session = session_id.clone();
            tasks.spawn(async move {
                let won = rotating
                    .rotate_refresh_token(&old.token_hash, &successor, at(100))
                    .await
                    .unwrap_or_else(|_| {
                        panic!("the rotation of {rotating_session} failed (deadlock?)")
                    });
                (rotating_session, Some(won))
            });
            let revoking = store.clone();
            tasks.spawn(async move {
                revoking
                    .revoke_session_and_tokens(&session_id, at(100), RevocationReason::Logout)
                    .await
                    .unwrap_or_else(|_| panic!("the sign-out of {session_id} failed (deadlock?)"));
                (session_id, None)
            });
        }
        let mut won = std::collections::BTreeMap::<String, bool>::new();
        for (session, outcome) in tasks.join_all().await {
            if let Some(outcome) = outcome {
                won.insert(session, outcome);
            }
        }
        for (session, won) in won {
            assert_revoked_whatever_the_rotation_did(&store, &session, won).await;
        }
    }
}

/// A sign-out of every session of a user (which an account deletion, a password change and the
/// enabling of a second factor share) racing a refresh. The session that the revocation spares is
/// left exactly as it was.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_sign_out_of_all_sessions_racing_a_rotation_never_deadlocks(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const USERS: usize = 20;
    const ROUNDS: usize = 10;
    let store = PgSessionStore::new(busy_pool(options, connect).await);

    for round in 0..ROUNDS {
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..USERS {
            let user = format!("u{round}-{index}");
            let target = format!("s{round}-{index}-target");
            let spared = format!("s{round}-{index}-spared");
            let user_index = round.saturating_mul(USERS).saturating_add(index);
            for session_id in [&target, &spared] {
                store
                    .insert_session(&session(session_id, &user))
                    .await
                    .unwrap();
            }
            let mut old = numbered(&format!("{target}-old"), &target, number_of(user_index, 0));
            old.user_id.clone_from(&user);
            let mut kept = numbered(&format!("{spared}-old"), &spared, number_of(user_index, 1));
            kept.user_id.clone_from(&user);
            store.insert_refresh_token(&old).await.unwrap();
            store.insert_refresh_token(&kept).await.unwrap();
            let mut successor =
                numbered(&format!("{target}-new"), &target, number_of(user_index, 2));
            successor.user_id.clone_from(&user);
            let rotating = store.clone();
            let rotating_session = target.clone();
            tasks.spawn(async move {
                let won = rotating
                    .rotate_refresh_token(&old.token_hash, &successor, at(100))
                    .await
                    .unwrap_or_else(|_| {
                        panic!("the rotation of {rotating_session} failed (deadlock?)")
                    });
                (rotating_session, Some(won))
            });
            let revoking = store.clone();
            tasks.spawn(async move {
                revoking
                    .revoke_by_user(&user, Some(&spared), at(100), RevocationReason::Logout)
                    .await
                    .unwrap_or_else(|_| panic!("the sign-out of {user} failed (deadlock?)"));
                (spared, None)
            });
        }
        let mut spared_sessions = Vec::new();
        let mut won = std::collections::BTreeMap::<String, bool>::new();
        for (session, outcome) in tasks.join_all().await {
            match outcome {
                Some(outcome) => {
                    won.insert(session, outcome);
                }
                None => spared_sessions.push(session),
            }
        }
        for (session, won) in won {
            assert_revoked_whatever_the_rotation_did(&store, &session, won).await;
        }
        for session in spared_sessions {
            let stored_session = store
                .find_session(&session, at(100))
                .await
                .unwrap()
                .unwrap();
            assert!(stored_session.revoked_at.is_none(), "{session} is spared");
            let stored = store.refresh_tokens_of_session(&session).await.unwrap();
            assert!(
                stored.iter().all(|stored| stored.revoked_at.is_none()),
                "{session}: the tokens of the spared session stay"
            );
        }
    }
}

/// A rotated token of the session, inside the grace window, and an active sibling: the rows that a
/// reuse and a rotation both touch.
async fn grace_session(
    store: &PgSessionStore,
    session_id: &str,
    session_index: usize,
) -> (RefreshToken, RefreshToken) {
    store
        .insert_session(&session(session_id, "u1"))
        .await
        .unwrap();
    let rotated = numbered(
        &format!("{session_id}-a"),
        session_id,
        number_of(session_index, 0),
    );
    let active = numbered(
        &format!("{session_id}-b"),
        session_id,
        number_of(session_index, 1),
    );
    store.insert_refresh_token(&rotated).await.unwrap();
    store.insert_refresh_token(&active).await.unwrap();
    assert!(
        store
            .mark_rotated_if_active(&rotated.token_hash, at(100))
            .await
            .unwrap()
    );
    (rotated, active)
}

/// A reuse inside the grace window stores its successor and supersedes the other tokens, and a
/// rotation of the sibling does the same: with the session lock first in both, neither waits for the
/// other's token rows, so none ends with a deadlock error (40P01) and one active token is left.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_grace_reuse_racing_a_rotation_of_the_same_session_never_deadlocks(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const SESSIONS: usize = 20;
    const ROUNDS: usize = 10;
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    let window_started_at = at(130).checked_sub(GRACE_WINDOW).unwrap();

    for round in 0..ROUNDS {
        let mut tasks = tokio::task::JoinSet::new();
        let mut sessions = Vec::new();
        for index in 0..SESSIONS {
            let session_id = format!("s{round}-{index}");
            let session_index = round.saturating_mul(SESSIONS).saturating_add(index);
            let (rotated, active) = grace_session(&store, &session_id, session_index).await;
            let reuse_successor = numbered(
                &format!("{session_id}-r"),
                &session_id,
                number_of(session_index, 2),
            );
            let rotation_successor = numbered(
                &format!("{session_id}-n"),
                &session_id,
                number_of(session_index, 3),
            );
            let reusing = store.clone();
            let reused_session = session_id.clone();
            tasks.spawn(async move {
                reusing
                    .reuse_refresh_token_in_grace(
                        &rotated.token_hash,
                        window_started_at,
                        &reuse_successor,
                        at(130),
                    )
                    .await
                    .unwrap_or_else(|_| panic!("the reuse in {reused_session} failed (deadlock?)"));
            });
            let rotating = store.clone();
            let rotated_session = session_id.clone();
            tasks.spawn(async move {
                rotating
                    .rotate_refresh_token(&active.token_hash, &rotation_successor, at(130))
                    .await
                    .unwrap_or_else(|_| {
                        panic!("the rotation in {rotated_session} failed (deadlock?)")
                    });
            });
            sessions.push(session_id);
        }
        tasks.join_all().await;
        for session_id in sessions {
            let stored = store.refresh_tokens_of_session(&session_id).await.unwrap();
            let active = stored
                .iter()
                .filter(|stored| stored.rotated_at.is_none() && stored.revoked_at.is_none())
                .count();
            assert_eq!(active, 1, "{session_id}: exactly one active token");
        }
    }
}

/// A reuse inside the grace window and a sign-out of the session at once: the sign-out must leave
/// no active token, whatever the order (the reuse used to run outside the session lock, so a
/// successor could be stored after the revocation read the tokens).
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_grace_reuse_racing_a_sign_out_never_leaves_an_active_token_on_a_revoked_session(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    const SESSIONS: usize = 20;
    const ROUNDS: usize = 10;
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    let window_started_at = at(130).checked_sub(GRACE_WINDOW).unwrap();

    for round in 0..ROUNDS {
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..SESSIONS {
            let session_id = format!("s{round}-{index}");
            let session_index = round.saturating_mul(SESSIONS).saturating_add(index);
            store
                .insert_session(&session(&session_id, "u1"))
                .await
                .unwrap();
            let rotated = numbered(
                &format!("{session_id}-a"),
                &session_id,
                number_of(session_index, 0),
            );
            store.insert_refresh_token(&rotated).await.unwrap();
            assert!(
                store
                    .mark_rotated_if_active(&rotated.token_hash, at(100))
                    .await
                    .unwrap()
            );
            let successor = numbered(
                &format!("{session_id}-r"),
                &session_id,
                number_of(session_index, 2),
            );
            let reusing = store.clone();
            let reused_session = session_id.clone();
            tasks.spawn(async move {
                let won = reusing
                    .reuse_refresh_token_in_grace(
                        &rotated.token_hash,
                        window_started_at,
                        &successor,
                        at(130),
                    )
                    .await
                    .unwrap_or_else(|_| panic!("the reuse in {reused_session} failed (deadlock?)"));
                (reused_session, Some(won))
            });
            let revoking = store.clone();
            tasks.spawn(async move {
                revoking
                    .revoke_session_and_tokens(&session_id, at(100), RevocationReason::Logout)
                    .await
                    .unwrap_or_else(|_| panic!("the sign-out of {session_id} failed (deadlock?)"));
                (session_id, None)
            });
        }
        let mut won = std::collections::BTreeMap::<String, bool>::new();
        for (session, outcome) in tasks.join_all().await {
            if let Some(outcome) = outcome {
                won.insert(session, outcome);
            }
        }
        for (session, won) in won {
            assert_revoked_whatever_the_rotation_did(&store, &session, won).await;
        }
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_of_an_expired_session_is_not_read_with_it(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    // The token outlives its session (which ends at 1000), so at 1001 only the session has expired.
    let mut stored_token = token("t1", "s1", "u1", 'a');
    stored_token.expires_at = at(2_000);
    store.insert_session(&session("s1", "u1")).await.unwrap();
    store.insert_refresh_token(&stored_token).await.unwrap();

    let live = store
        .find_refresh_token_with_session(&hash('a'), at(1_000))
        .await
        .unwrap();
    let late = store
        .find_refresh_token_with_session(&hash('a'), at(1_001))
        .await
        .unwrap();

    assert!(live.is_some());
    assert!(late.is_none(), "an expired session is not found");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_token_is_not_rotated_and_stores_no_successor(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    let mut successor = token("t2", "s1", "u1", 'b');
    successor.expires_at = at(2_000);

    for now in [at(1_000), at(1_001)] {
        let won = store
            .rotate_refresh_token(&hash('a'), &successor, now)
            .await
            .unwrap();
        assert!(!won);
    }

    assert!(
        store
            .find_refresh_token(&hash('b'), at(1_000))
            .await
            .unwrap()
            .is_none()
    );
}

/// A token that was rotated at 990, inside its grace window until it ends at 1000.
async fn rotated_just_before_the_expiry(store: &PgSessionStore) {
    store
        .insert_refresh_token(&token("t1", "s1", "u1", 'a'))
        .await
        .unwrap();
    assert!(
        store
            .mark_rotated_if_active(&hash('a'), at(990))
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_grace_guard_refuses_an_expired_token_inside_its_window(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    rotated_just_before_the_expiry(&store).await;
    let window_started_at = at(950);

    for now in [at(1_000), at(1_001)] {
        let spent = store
            .mark_grace_used_if_eligible(&hash('a'), window_started_at, now)
            .await
            .unwrap();
        assert!(!spent);
    }

    assert!(
        store
            .mark_grace_used_if_eligible(&hash('a'), window_started_at, at(999))
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_grace_reuse_of_an_expired_token_stores_no_successor(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    rotated_just_before_the_expiry(&store).await;
    let mut successor = token("t2", "s1", "u1", 'b');
    successor.expires_at = at(2_000);

    for now in [at(1_000), at(1_001)] {
        let won = store
            .reuse_refresh_token_in_grace(&hash('a'), at(950), &successor, now)
            .await
            .unwrap();
        assert!(!won);
    }

    assert!(
        store
            .find_refresh_token(&hash('b'), at(1_000))
            .await
            .unwrap()
            .is_none()
    );
}
