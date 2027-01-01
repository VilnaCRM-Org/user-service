use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::log::LogRecorder;
use user_domain::confirmation::{MailedWriteError, Registration, RegistrationStore as _};
use user_domain::user::{UserRepository as _, UserRepositoryError};
use user_infrastructure::persistence::PgUserRepository;

use crate::registrations::{count, registration, store};
use crate::support::drop_table;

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
async fn a_failure_at_the_fifth_insert_writes_no_row_and_logs_its_cause(pool: PgPool) {
    let (recorder, _guard) = LogRecorder::install();
    let mut batch: Vec<Registration> = (1..=6).map(distinct).collect();
    batch[4].token.token_hash = batch[0].token.token_hash.clone();

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable.into()));
    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
    let lines = recorder.lines();
    let failed: Vec<_> = lines
        .iter()
        .filter(|line| line.message == "a registration could not be stored")
        .collect();
    assert_eq!(failed.len(), 1, "{lines:?}");
    assert_eq!(failed[0].level, tracing::Level::WARN);
    let cause = failed[0].field("error").unwrap();
    assert!(cause.contains("confirmation_tokens_pkey"), "{cause}");
    assert!(!cause.contains(&batch[0].token.token_hash), "{cause}");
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
        Err(MailedWriteError::Store(
            UserRepositoryError::DuplicateEmail { .. }
        ))
    ));
    assert_eq!(counts(&pool).await, [1, 1, 1, 1]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_empty_batch_writes_nothing(pool: PgPool) {
    store(&pool).register_all(&[]).await.unwrap();

    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_an_account_owns_is_named_in_the_refusal(pool: PgPool) {
    let store = store(&pool);
    store.register(&distinct(9)).await.unwrap();
    let mut batch: Vec<Registration> = (1..=3).map(distinct).collect();
    batch.push(registration(19, "USER9@example.com"));
    batch[3].token.token_hash = format!("{:064x}", 99_u32);

    let result = store.register_all(&batch).await;

    assert_eq!(
        result,
        Err(UserRepositoryError::DuplicateEmail {
            email: "USER9@example.com".to_owned()
        }
        .into())
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_address_that_two_registrations_of_the_batch_share_names_the_later_one(pool: PgPool) {
    let mut batch: Vec<Registration> = (1..=3).map(distinct).collect();
    batch.push(registration(30, "USER2@example.com"));
    batch[3].token.token_hash = format!("{:064x}", 99_u32);

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(
        result,
        Err(UserRepositoryError::DuplicateEmail {
            email: "USER2@example.com".to_owned()
        }
        .into())
    );
    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_events_and_the_mails_follow_the_order_of_the_batch(pool: PgPool) {
    let batch: Vec<Registration> = (1..=5).map(distinct).collect();
    let expected: Vec<String> = batch
        .iter()
        .map(|registration| registration.user.id().to_string())
        .collect();

    store(&pool).register_all(&batch).await.unwrap();

    let events: Vec<String> =
        sqlx::query_scalar("SELECT record_key FROM outbox_messages ORDER BY position")
            .fetch_all(&pool)
            .await
            .unwrap();
    let mails: Vec<String> =
        sqlx::query_scalar("SELECT record_key FROM mail_deliveries ORDER BY created_at, event_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(events, expected);
    let mut sorted_mails = mails;
    sorted_mails.sort();
    let mut sorted_expected = expected;
    sorted_expected.sort();
    assert_eq!(sorted_mails, sorted_expected);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_stores_the_same_rows_as_the_registrations_one_by_one(pool: PgPool) {
    let single = store(&pool);
    for number in 1..=3 {
        single.register(&distinct(number)).await.unwrap();
    }
    let batch: Vec<Registration> = (4..=6).map(distinct).collect();
    single.register_all(&batch).await.unwrap();

    let users: Vec<(String, bool, Option<bool>)> = sqlx::query_as(
        "SELECT initials, confirmed, has_password FROM users ORDER BY normalized_email",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let tokens: Vec<(i32, bool)> = sqlx::query_as(
        "SELECT times_sent, expires_at > allowed_to_send_after FROM confirmation_tokens \
         ORDER BY email",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(users.windows(2).all(|pair| pair[0] == pair[1]));
    assert!(tokens.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(counts(&pool).await, [6, 6, 6, 6]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_database_that_cannot_begin_a_transaction_reports_unavailable(pool: PgPool) {
    let batch: Vec<Registration> = (1..=2).map(distinct).collect();
    let store = store(&pool);
    pool.close().await;

    let result = store.register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable.into()));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_whose_events_cannot_be_appended_writes_no_row(pool: PgPool) {
    let batch: Vec<Registration> = (1..=3).map(distinct).collect();
    drop_table(&pool, "outbox_messages").await;

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable.into()));
    assert_eq!(count(&pool, "users").await, 0);
    assert_eq!(count(&pool, "confirmation_tokens").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_batch_whose_mails_cannot_be_queued_writes_no_row(pool: PgPool) {
    let batch: Vec<Registration> = (1..=3).map(distinct).collect();
    drop_table(&pool, "mail_deliveries").await;

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable.into()));
    assert_eq!(count(&pool, "users").await, 0);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
}

/// A trigger that is deferred to the commit: every statement of the batch succeeds and the commit
/// itself fails, which nothing before it can tell.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_commit_that_fails_writes_no_row_and_reports_unavailable(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_at_commit() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'refused at commit'; END $$; \
         CREATE CONSTRAINT TRIGGER refuse_users AFTER INSERT ON users \
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION refuse_at_commit()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let batch: Vec<Registration> = (1..=3).map(distinct).collect();

    let result = store(&pool).register_all(&batch).await;

    assert_eq!(result, Err(UserRepositoryError::Unavailable.into()));
    assert_eq!(counts(&pool).await, [0, 0, 0, 0]);
}
