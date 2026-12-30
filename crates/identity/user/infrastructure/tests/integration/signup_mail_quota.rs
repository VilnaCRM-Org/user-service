//! The daily limit of the sign-up mails, counted in the transaction that orders the mail.

use std::sync::Arc;
use std::time::Duration;

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::confirmation::{
    MailLimitScope, MailedWriteError, Registration, RegistrationStore as _,
};
use user_infrastructure::persistence::PgRegistrationStore;

use crate::registrations::{count, limited_store, quota, registration};
use crate::support::{at, drop_table};

const DAY: u64 = 86_400;

fn limited(pool: &PgPool, limit: u32) -> PgRegistrationStore {
    limited_store(pool, quota(limit, 0), 0)
}

fn distinct(number: u128) -> Registration {
    let mut one = registration(number, &format!("user{number}@example.com"));
    one.token.token_hash = format!("{number:064x}");
    one
}

async fn ordered(pool: &PgPool) -> Vec<i32> {
    sqlx::query_scalar("SELECT ordered FROM signup_mail_days ORDER BY day")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_mail_after_the_last_of_the_day_is_refused_and_writes_nothing(pool: PgPool) {
    let store = limited(&pool, 2);
    store.register(&distinct(1)).await.unwrap();
    store.register(&distinct(2)).await.unwrap();

    let error = store.register(&distinct(3)).await.unwrap_err();

    let MailedWriteError::Limit(reached) = error else {
        panic!("the limit is expected: {error:?}");
    };
    assert_eq!(reached.scope, MailLimitScope::Everyone);
    assert_eq!(
        reached.retry_after,
        Duration::from_secs(DAY.saturating_sub(seconds_of_day()))
    );
    assert_eq!(count(&pool, "users").await, 2);
    assert_eq!(count(&pool, "outbox_messages").await, 2);
    assert_eq!(count(&pool, "mail_deliveries").await, 2);
    assert_eq!(ordered(&pool).await, [2]);
}

fn seconds_of_day() -> u64 {
    at(0)
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .checked_rem(DAY)
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_next_day_starts_at_zero(pool: PgPool) {
    limited(&pool, 1).register(&distinct(1)).await.unwrap();
    let tomorrow = limited_store(&pool, quota(1, 0), DAY);

    tomorrow.register(&distinct(2)).await.unwrap();

    assert_eq!(ordered(&pool).await, [1, 1]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registration_that_fails_uses_no_mail_of_the_day(pool: PgPool) {
    let store = limited(&pool, 2);
    store.register(&distinct(1)).await.unwrap();
    let mut taken = distinct(2);
    taken.token.token_hash = distinct(1).token.token_hash;

    store.register(&taken).await.unwrap_err();

    assert_eq!(ordered(&pool).await, [1]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_that_does_not_fit_is_refused_as_a_whole(pool: PgPool) {
    let store = limited(&pool, 3);
    store
        .register_all(&[distinct(1), distinct(2)])
        .await
        .unwrap();

    let error = store
        .register_all(&[distinct(3), distinct(4)])
        .await
        .unwrap_err();

    assert!(matches!(error, MailedWriteError::Limit(_)), "{error:?}");
    assert_eq!(count(&pool, "users").await, 2);
    assert_eq!(ordered(&pool).await, [2]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_registrations_never_order_more_than_the_limit(pool: PgPool) {
    let store = Arc::new(limited(&pool, 3));
    let mut tasks = tokio::task::JoinSet::new();
    for number in 1..=8 {
        let store = Arc::clone(&store);
        tasks.spawn(async move { store.register(&distinct(number)).await.is_ok() });
    }

    let stored = tasks
        .join_all()
        .await
        .into_iter()
        .filter(|one| *one)
        .count();

    assert_eq!(stored, 3);
    assert_eq!(count(&pool, "mail_deliveries").await, 3);
    assert_eq!(ordered(&pool).await, [3]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_limit_of_zero_counts_nothing(pool: PgPool) {
    limited(&pool, 0).register(&distinct(1)).await.unwrap();

    assert_eq!(ordered(&pool).await, Vec::<i32>::new());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_count_that_cannot_be_read_stops_the_registration(pool: PgPool) {
    let store = limited(&pool, 5);
    drop_table(&pool, "signup_mail_days").await;

    let error = store.register(&distinct(1)).await.unwrap_err();

    assert!(matches!(error, MailedWriteError::Store(_)), "{error:?}");
    assert_eq!(count(&pool, "users").await, 0);
}

/// Another account with the address of `distinct(1)`, as after a deletion: only the mail counts here.
fn again(number: u128, recipient: &str) -> Registration {
    let mut one = distinct(number);
    for mail in &mut one.mails {
        recipient.clone_into(&mut mail.recipient);
    }
    one
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn one_address_gets_no_more_than_its_limit_and_other_addresses_still_do(pool: PgPool) {
    let store = limited_store(&pool, quota(0, 2), 0);
    store.register(&again(1, "ann@example.com")).await.unwrap();
    store.register(&again(2, " ANN@example.com")).await.unwrap();

    let error = store
        .register(&again(3, "ann@example.com"))
        .await
        .unwrap_err();

    let MailedWriteError::Limit(reached) = error else {
        panic!("the limit is expected: {error:?}");
    };
    assert_eq!(reached.scope, MailLimitScope::Recipient);
    assert_eq!(
        reached.retry_after,
        Duration::from_secs(DAY.saturating_sub(seconds_of_day()))
    );
    assert_eq!(count(&pool, "users").await, 2);
    assert_eq!(count(&pool, "mail_deliveries").await, 2);
    store.register(&again(4, "bob@example.com")).await.unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_limit_of_an_address_ends_with_the_day(pool: PgPool) {
    limited_store(&pool, quota(0, 1), 0)
        .register(&again(1, "ann@example.com"))
        .await
        .unwrap();

    limited_store(&pool, quota(0, 1), DAY)
        .register(&again(2, "ann@example.com"))
        .await
        .unwrap();

    assert_eq!(count(&pool, "mail_deliveries").await, 2);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_mail_refused_for_its_address_is_not_taken_from_the_day(pool: PgPool) {
    let store = limited_store(&pool, quota(9, 1), 0);
    store.register(&again(1, "ann@example.com")).await.unwrap();

    store
        .register_all(&[again(2, "bob@example.com"), again(3, "ann@example.com")])
        .await
        .unwrap_err();

    assert_eq!(ordered(&pool).await, [1]);
    let counted: Vec<i32> = sqlx::query_scalar("SELECT ordered FROM signup_mail_recipients")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(counted, [1]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_with_one_address_too_often_is_refused(pool: PgPool) {
    let store = limited_store(&pool, quota(0, 1), 0);

    let error = store
        .register_all(&[again(1, "ann@example.com"), again(2, "ann@example.com")])
        .await
        .unwrap_err();

    assert!(matches!(error, MailedWriteError::Limit(_)), "{error:?}");
    assert_eq!(count(&pool, "users").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_cannot_be_counted_stops_the_registration(pool: PgPool) {
    let store = limited_store(&pool, quota(0, 5), 0);
    drop_table(&pool, "signup_mail_recipients").await;

    let error = store.register(&distinct(1)).await.unwrap_err();

    assert!(matches!(error, MailedWriteError::Store(_)), "{error:?}");
}
