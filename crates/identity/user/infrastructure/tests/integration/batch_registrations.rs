use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use user_domain::confirmation::{Registration, RegistrationStore as _};
use user_domain::user::{UserRepository as _, UserRepositoryError};
use user_infrastructure::persistence::PgUserRepository;

use crate::registrations::{count, registration, store};

/// A registration whose token digest is its own, so that registrations do not collide.
fn distinct(number: u128) -> Registration {
    let mut one = registration(number, &format!("user{number}@example.com"));
    one.token.token_hash = format!("{number:064x}");
    one
}

async fn counts(pool: &PgPool) -> [i64; 4] {
    [
        count(pool, "users").await,
        count(pool, "confirmation_tokens").await,
        count(pool, "outbox_messages").await,
        count(pool, "mail_deliveries").await,
    ]
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_writes_every_account_token_event_and_mail_together(pool: PgPool) {
    let batch: Vec<Registration> = (1..=6).map(distinct).collect();

    store(&pool).register_all(&batch).await.unwrap();

    assert_eq!(counts(&pool).await, [6, 6, 6, 6]);
    let saved = PgUserRepository::new(pool.clone())
        .find_by_email("user3@example.com")
        .await
        .unwrap();
    assert!(saved.is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_at_the_fifth_insert_writes_no_row(pool: PgPool) {
    let mut batch: Vec<Registration> = (1..=6).map(distinct).collect();
    batch[4].token.token_hash = batch[0].token.token_hash.clone();

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable));
    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_an_account_owns_refuses_the_whole_batch(pool: PgPool) {
    let store = store(&pool);
    store.register(&distinct(9)).await.unwrap();
    let mut batch: Vec<Registration> = (1..=3).map(distinct).collect();
    batch.push(registration(19, "USER9@example.com"));
    batch[3].token.token_hash = format!("{:064x}", 99_u32);

    let result = store.register_all(&batch).await;

    assert!(matches!(
        result,
        Err(UserRepositoryError::DuplicateEmail { .. })
    ));
    assert_eq!(counts(&pool).await, [1, 1, 1, 1]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_empty_batch_writes_nothing(pool: PgPool) {
    store(&pool).register_all(&[]).await.unwrap();

    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
}
