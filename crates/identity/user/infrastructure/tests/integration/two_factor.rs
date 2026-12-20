use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::two_factor::{RecoveryCode, TwoFactorStore as _};
use user_domain::user::{EventContext, UserRepository as _};
use user_infrastructure::persistence::{PgTwoFactorStore, PgUserRepository};

use crate::support::{WRITERS, at, busy_pool, id, user};

fn code(id: &str, user_id: &str) -> RecoveryCode {
    RecoveryCode::new(id.to_owned(), user_id.to_owned(), format!("hash-{id}"))
}

fn batch(user_id: &str) -> Vec<RecoveryCode> {
    (1..=8)
        .map(|n| code(&format!("{user_id}-c{n}"), user_id))
        .collect()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_reads_back_and_counts_as_unused(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();

    let found = store.find_recovery_codes("u1").await.unwrap();

    assert_eq!(found, batch("u1"));
    assert_eq!(store.count_unused_recovery_codes("u1").await.unwrap(), 8);
    assert_eq!(store.count_unused_recovery_codes("other").await.unwrap(), 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn replacing_a_batch_removes_the_old_codes_of_that_user_only(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();
    store
        .replace_recovery_codes("u2", &batch("u2"))
        .await
        .unwrap();

    store
        .replace_recovery_codes("u1", &[code("fresh", "u1")])
        .await
        .unwrap();

    let u1 = store.find_recovery_codes("u1").await.unwrap();
    assert_eq!(u1, vec![code("fresh", "u1")]);
    assert_eq!(store.find_recovery_codes("u2").await.unwrap().len(), 8);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_replacement_may_reuse_the_identifier_of_an_old_code(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();
    let mut reused = code("u1-c1", "u1");
    reused.code_hash = "hash-new".to_owned();

    store
        .replace_recovery_codes("u1", &[reused.clone(), code("u1-c2", "u1")])
        .await
        .unwrap();

    assert_eq!(
        store.find_recovery_codes("u1").await.unwrap(),
        vec![reused, code("u1-c2", "u1")]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_replacement_keeps_the_old_batch(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();

    // The second code repeats an identifier, so the insert fails and the transaction rolls back.
    let result = store
        .replace_recovery_codes("u1", &[code("dup", "u1"), code("dup", "u1")])
        .await;

    assert!(result.is_err());
    assert_eq!(store.find_recovery_codes("u1").await.unwrap(), batch("u1"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_spent_code_is_stored_with_its_time_and_is_not_counted(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();

    assert!(store.mark_recovery_code_used("u1-c1", at(5)).await.unwrap());
    assert!(!store.mark_recovery_code_used("u1-c1", at(6)).await.unwrap());
    assert!(
        !store
            .mark_recovery_code_used("missing", at(6))
            .await
            .unwrap()
    );

    let found = store.find_recovery_codes("u1").await.unwrap();
    let spent = found.iter().find(|c| c.id == "u1-c1").unwrap();
    assert_eq!(spent.used_at, Some(at(5)));
    assert_eq!(store.count_unused_recovery_codes("u1").await.unwrap(), 7);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_uses_of_one_recovery_code_exactly_one_succeeds(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgTwoFactorStore::new(busy_pool(options, connect).await);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move { store.mark_recovery_code_used("u1-c1", at(1_100)).await });
    }
    let results = tasks.join_all().await;

    let won = results.into_iter().filter(|r| *r.as_ref().unwrap()).count();
    assert_eq!(won, 1);
    assert_eq!(store.count_unused_recovery_codes("u1").await.unwrap(), 7);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_the_codes_of_a_user_answers_how_many_went(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);
    store
        .replace_recovery_codes("u1", &batch("u1"))
        .await
        .unwrap();
    store
        .replace_recovery_codes("u2", &batch("u2"))
        .await
        .unwrap();

    assert_eq!(store.delete_recovery_codes("u1").await.unwrap(), 8);
    assert_eq!(store.delete_recovery_codes("u1").await.unwrap(), 0);
    assert_eq!(store.find_recovery_codes("u1").await.unwrap(), Vec::new());
    assert_eq!(store.find_recovery_codes("u2").await.unwrap().len(), 8);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_time_step_only_moves_forward(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let store = PgTwoFactorStore::new(pool);
    let mut stored = user(1, "ann@example.com");
    stored.disable_two_factor(EventContext {
        event_id: id(90),
        occurred_at: at(0),
    });
    users.save(&stored).await.unwrap();
    let user_id = id(1).to_string();

    assert!(store.advance_totp_timestep(&user_id, 10).await.unwrap());
    assert!(!store.advance_totp_timestep(&user_id, 10).await.unwrap());
    assert!(!store.advance_totp_timestep(&user_id, 9).await.unwrap());
    assert!(store.advance_totp_timestep(&user_id, 11).await.unwrap());

    let found = users.find_by_id(&user_id).await.unwrap().unwrap();
    assert_eq!(found.last_accepted_totp_timestep(), Some(11));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unknown_or_malformed_user_never_advances(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool);

    assert!(
        !store
            .advance_totp_timestep(&id(9).to_string(), 1)
            .await
            .unwrap()
    );
    assert!(!store.advance_totp_timestep("not-a-uuid", 1).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_checks_of_one_code_exactly_one_wins(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    let users = PgUserRepository::new(pool.clone());
    let mut stored = user(1, "ann@example.com");
    stored.disable_two_factor(EventContext {
        event_id: id(90),
        occurred_at: at(0),
    });
    users.save(&stored).await.unwrap();
    let store = PgTwoFactorStore::new(pool);
    let user_id = id(1).to_string();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        let user_id = user_id.clone();
        tasks.spawn(async move { store.advance_totp_timestep(&user_id, 500).await });
    }
    let results = tasks.join_all().await;

    let won = results.into_iter().filter(|r| *r.as_ref().unwrap()).count();
    assert_eq!(won, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let store = PgTwoFactorStore::new(pool.clone());
    pool.close().await;

    assert!(store.replace_recovery_codes("u1", &[]).await.is_err());
    assert!(store.find_recovery_codes("u1").await.is_err());
    assert!(store.count_unused_recovery_codes("u1").await.is_err());
    assert!(store.mark_recovery_code_used("c", at(1)).await.is_err());
    assert!(store.delete_recovery_codes("u1").await.is_err());
    assert!(
        store
            .advance_totp_timestep(&id(1).to_string(), 1)
            .await
            .is_err()
    );
}
