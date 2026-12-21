use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::two_factor::{RecoveryCode, TwoFactorStore as _};
use user_domain::user::{EventContext, UserRepository as _};
use user_infrastructure::persistence::{PgTwoFactorStore, PgUserRepository};

use crate::support::{WRITERS, at, busy_pool, id, user};

const U1: &str = "00000000-0000-0000-0000-000000000001";
const U2: &str = "00000000-0000-0000-0000-000000000002";

fn first_code(user_id: &str) -> String {
    format!("{user_id}-c1")
}

/// Stores the users `numbers`, each with two-factor authentication on: a replacement of the codes
/// locks the row of the user and refuses a user that is gone or has it off.
async fn enrolled(pool: &PgPool, numbers: &[u128]) {
    for number in numbers {
        PgUserRepository::new(pool.clone())
            .save(&user(*number, &format!("user{number}@example.com")))
            .await
            .unwrap();
    }
}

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
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();

    let found = store.find_recovery_codes(U1).await.unwrap();

    assert_eq!(found, batch(U1));
    assert_eq!(store.count_unused_recovery_codes(U1).await.unwrap(), 8);
    assert_eq!(store.count_unused_recovery_codes("other").await.unwrap(), 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn replacing_a_batch_removes_the_old_codes_of_that_user_only(pool: PgPool) {
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();
    store.replace_recovery_codes(U2, &batch(U2)).await.unwrap();

    store
        .replace_recovery_codes(U1, &[code("fresh", U1)])
        .await
        .unwrap();

    let u1 = store.find_recovery_codes(U1).await.unwrap();
    assert_eq!(u1, vec![code("fresh", U1)]);
    assert_eq!(store.find_recovery_codes(U2).await.unwrap().len(), 8);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_replacement_may_reuse_the_identifier_of_an_old_code(pool: PgPool) {
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();
    let mut reused = code(&first_code(U1), U1);
    reused.code_hash = "hash-new".to_owned();

    store
        .replace_recovery_codes(U1, &[reused.clone(), code(&format!("{U1}-c2"), U1)])
        .await
        .unwrap();

    assert_eq!(
        store.find_recovery_codes(U1).await.unwrap(),
        vec![reused, code(&format!("{U1}-c2"), U1)]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failed_replacement_keeps_the_old_batch(pool: PgPool) {
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();

    // The second code repeats an identifier, so the insert fails and the transaction rolls back.
    let result = store
        .replace_recovery_codes(U1, &[code("dup", U1), code("dup", U1)])
        .await;

    assert!(result.is_err());
    assert_eq!(store.find_recovery_codes(U1).await.unwrap(), batch(U1));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_spent_code_is_stored_with_its_time_and_is_not_counted(pool: PgPool) {
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();

    assert!(
        store
            .mark_recovery_code_used(&first_code(U1), at(5))
            .await
            .unwrap()
    );
    assert!(
        !store
            .mark_recovery_code_used(&first_code(U1), at(6))
            .await
            .unwrap()
    );
    assert!(
        !store
            .mark_recovery_code_used("missing", at(6))
            .await
            .unwrap()
    );

    let found = store.find_recovery_codes(U1).await.unwrap();
    let spent = found.iter().find(|c| c.id == first_code(U1)).unwrap();
    assert_eq!(spent.used_at, Some(at(5)));
    assert_eq!(store.count_unused_recovery_codes(U1).await.unwrap(), 7);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_uses_of_one_recovery_code_exactly_one_succeeds(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..WRITERS {
        let store = store.clone();
        tasks.spawn(async move {
            store
                .mark_recovery_code_used(&first_code(U1), at(1_100))
                .await
        });
    }
    let results = tasks.join_all().await;

    let won = results.into_iter().filter(|r| *r.as_ref().unwrap()).count();
    assert_eq!(won, 1);
    assert_eq!(store.count_unused_recovery_codes(U1).await.unwrap(), 7);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_the_codes_of_a_user_answers_how_many_went(pool: PgPool) {
    enrolled(&pool, &[1, 2]).await;
    let store = PgTwoFactorStore::new(pool);
    store.replace_recovery_codes(U1, &batch(U1)).await.unwrap();
    store.replace_recovery_codes(U2, &batch(U2)).await.unwrap();

    assert_eq!(store.delete_recovery_codes(U1).await.unwrap(), 8);
    assert_eq!(store.delete_recovery_codes(U1).await.unwrap(), 0);
    assert_eq!(store.find_recovery_codes(U1).await.unwrap(), Vec::new());
    assert_eq!(store.find_recovery_codes(U2).await.unwrap().len(), 8);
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

/// Two regenerations at once used to leave both batches valid under READ COMMITTED: each delete
/// missed the rows that the other inserted. With the row of the user locked first, the second waits
/// for the first and deletes its batch.
#[sqlx::test(migrator = "MIGRATOR")]
async fn two_concurrent_replacements_leave_exactly_one_batch_of_eight(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let pool = busy_pool(options, connect).await;
    enrolled(&pool, &[1]).await;
    let store = PgTwoFactorStore::new(pool);
    for round in 0..20 {
        let mut tasks = tokio::task::JoinSet::new();
        for writer in 0..2 {
            let store = store.clone();
            let codes: Vec<RecoveryCode> = (1..=8)
                .map(|n| code(&format!("r{round}-w{writer}-c{n}"), U1))
                .collect();
            tasks.spawn(async move { store.replace_recovery_codes(U1, &codes).await });
        }
        for result in tasks.join_all().await {
            result.unwrap();
        }

        assert_eq!(
            store.find_recovery_codes(U1).await.unwrap().len(),
            8,
            "round {round}: exactly one batch is valid"
        );
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn codes_are_not_issued_for_a_user_that_is_gone_or_has_two_factor_off(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let mut off = user(1, "off@example.com");
    off.disable_two_factor(EventContext {
        event_id: id(90),
        occurred_at: at(0),
    });
    users.save(&off).await.unwrap();
    let store = PgTwoFactorStore::new(pool);

    assert!(
        store
            .replace_recovery_codes(&id(1).to_string(), &batch(U1))
            .await
            .is_err()
    );
    assert!(
        store
            .replace_recovery_codes(&id(2).to_string(), &batch(U2))
            .await
            .is_err()
    );
    assert!(
        store
            .replace_recovery_codes("not-a-uuid", &batch("x"))
            .await
            .is_err()
    );
    assert_eq!(store.find_recovery_codes(U1).await.unwrap(), Vec::new());
}
