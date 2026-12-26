use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::session::{MAX_FAILED_ATTEMPTS, PendingTwoFactor, SessionStore as _};
use user_infrastructure::persistence::PgSessionStore;

use crate::support::{WRITERS, at, busy_pool};

fn pending(id: &str) -> PendingTwoFactor {
    PendingTwoFactor::begin(id.to_owned(), "u1".to_owned(), at(1_000)).with_remember_me()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_pending_step_reads_back_with_every_field(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    let mut stored = pending("p1");
    stored.record_failed_attempt();
    stored.record_failed_attempt();
    store.save_pending_two_factor(&stored).await.unwrap();

    let found = store
        .find_pending_two_factor("p1", at(1_001))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(found, stored);
    assert_eq!(found.expires_at, at(1_300));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn saving_a_step_again_replaces_it(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();
    let mut changed = pending("p1");
    changed.record_failed_attempt();

    store.save_pending_two_factor(&changed).await.unwrap();

    let found = store
        .find_pending_two_factor("p1", at(1_001))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.failed_attempts, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_expired_step_that_the_reaper_has_not_removed_is_rejected_by_the_predicate(
    pool: PgPool,
) {
    let store = PgSessionStore::new(pool);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();

    assert!(
        store
            .find_pending_two_factor("p1", at(1_300))
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .find_pending_two_factor("p1", at(1_301))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !store
            .consume_pending_two_factor("p1", at(1_301))
            .await
            .unwrap()
    );
    assert_eq!(
        store
            .reserve_pending_attempt("p1", at(1_301), 5)
            .await
            .unwrap(),
        None
    );
    assert!(
        store
            .find_pending_two_factor("missing", at(1_001))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_consumes_of_one_step_exactly_one_wins(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move { store.consume_pending_two_factor("p1", at(1_100)).await });
    }
    let results = tasks.join_all().await;

    let won = results
        .into_iter()
        .filter(|result| *result.as_ref().unwrap())
        .count();
    assert_eq!(won, 1);
    assert!(
        store
            .find_pending_two_factor("p1", at(1_100))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_reservations_on_one_step_exactly_five_succeed(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgSessionStore::new(busy_pool(options, connect).await);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move { store.reserve_pending_attempt("p1", at(1_100), 5).await });
    }
    let results = tasks.join_all().await;

    let mut counts: Vec<u32> = results
        .into_iter()
        .filter_map(|result| result.unwrap())
        .collect();
    counts.sort_unstable();
    assert_eq!(counts, vec![1, 2, 3, 4, 5]);
    let used_up = store.find_pending_two_factor("p1", at(1_100)).await;
    assert_eq!(used_up.unwrap(), None);
    // The stored count is five: one given back leaves four.
    store.release_pending_attempt("p1").await.unwrap();
    let found = store
        .find_pending_two_factor("p1", at(1_100))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.failed_attempts, 4);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_reservation_is_refused_on_an_exhausted_unknown_or_ended_step(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    let mut exhausted = pending("p1");
    for _ in 0..5 {
        exhausted.record_failed_attempt();
    }
    store.save_pending_two_factor(&exhausted).await.unwrap();

    assert_eq!(
        store
            .reserve_pending_attempt("p1", at(1_100), 5)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        store
            .reserve_pending_attempt("missing", at(1_100), 5)
            .await
            .unwrap(),
        None
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_attempt_can_be_reserved_again_and_the_count_stays_at_least_zero(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();
    let reserve = || store.reserve_pending_attempt("p1", at(1_100), 5);

    let first = reserve().await.unwrap();
    store.release_pending_attempt("p1").await.unwrap();
    store.release_pending_attempt("p1").await.unwrap();
    store.release_pending_attempt("missing").await.unwrap();
    let again = reserve().await.unwrap();

    assert_eq!((first, again), (Some(1), Some(1)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_step_without_an_attempt_left_is_found_no_more_until_one_is_given_back(pool: PgPool) {
    let store = PgSessionStore::new(pool);
    store.save_pending_two_factor(&pending("p1")).await.unwrap();
    for _attempt in 0..MAX_FAILED_ATTEMPTS {
        store
            .reserve_pending_attempt("p1", at(2), MAX_FAILED_ATTEMPTS)
            .await
            .unwrap();
    }

    let used_up = store.find_pending_two_factor("p1", at(2)).await.unwrap();
    store.release_pending_attempt("p1").await.unwrap();
    let given_back = store.find_pending_two_factor("p1", at(2)).await.unwrap();

    assert_eq!(used_up, None);
    assert_eq!(
        given_back.map(|step| step.failed_attempts),
        Some(MAX_FAILED_ATTEMPTS - 1)
    );
}
