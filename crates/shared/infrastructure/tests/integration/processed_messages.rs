//! The log of the processed messages against PostgreSQL.

use std::time::Duration;

use shared_domain::port::consumption::{Claim, MessageKey, ProcessedMessages as _};
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::processed_messages::{
    PgProcessedMessages, ProcessedWindow,
};
use sqlx::PgPool;

const WINDOW: ProcessedWindow = ProcessedWindow {
    lease: Duration::from_mins(5),
    retention: Duration::from_hours(24),
};

fn key(number: u128, event_type: &str) -> MessageKey {
    MessageKey {
        event_id: Uuid::from_uuid(uuid::Uuid::from_u128(number)),
        event_type: event_type.to_owned(),
    }
}

/// Claims a message that nobody holds and answers the token of the claim.
async fn take(pool: &PgPool, message: &MessageKey) -> Uuid {
    match log(pool).claim(message).await.unwrap() {
        Claim::Started(token) => token,
        other @ (Claim::Duplicate | Claim::InFlight) => {
            panic!("the message was not free: {other:?}")
        }
    }
}

fn log(pool: &PgPool) -> PgProcessedMessages {
    PgProcessedMessages::new(pool.clone(), WINDOW)
}

/// Moves every time of the log into the past, as a clock that ran on would.
async fn let_time_pass(pool: &PgPool, seconds: f64) {
    sqlx::query(
        "UPDATE processed_messages SET \
         lease_expires_at = lease_expires_at - make_interval(secs => $1), \
         expires_at = expires_at - make_interval(secs => $1)",
    )
    .bind(seconds)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_new_message_is_started_and_a_second_claim_finds_it_in_flight(pool: PgPool) {
    take(&pool, &key(1, "thing.created")).await;
    let second = log(&pool).claim(&key(1, "thing.created")).await.unwrap();

    assert_eq!(second, Claim::InFlight);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_completed_message_is_a_duplicate_until_its_retention_ends(pool: PgPool) {
    let message = key(1, "thing.created");
    let token = take(&pool, &message).await;
    let claimed_only = log(&pool).applied(&message).await.unwrap();
    log(&pool).complete(&message, token).await.unwrap();

    let within = log(&pool).claim(&message).await.unwrap();
    let remembered = log(&pool).applied(&message).await.unwrap();
    let_time_pass(&pool, 90_000.0).await;
    let forgotten = log(&pool).applied(&message).await.unwrap();
    take(&pool, &message).await;

    assert_eq!(within, Claim::Duplicate);
    assert_eq!((claimed_only, remembered, forgotten), (false, true, false));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_same_event_id_with_another_type_is_another_message(pool: PgPool) {
    let created = take(&pool, &key(1, "thing.created")).await;
    let removed = take(&pool, &key(1, "thing.removed")).await;

    assert_ne!(created, removed);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_lease_that_ran_out_is_taken_over(pool: PgPool) {
    let message = key(1, "thing.created");
    let first = take(&pool, &message).await;

    let_time_pass(&pool, 240.0).await;
    let held = log(&pool).claim(&message).await.unwrap();
    let_time_pass(&pool, 120.0).await;
    let second = take(&pool, &message).await;

    assert_eq!(held, Claim::InFlight);
    assert_ne!(first, second);
}

/// A worker that outlived its lease must not end the claim of the one that took over.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_worker_whose_lease_ran_out_changes_nothing(pool: PgPool) {
    let message = key(1, "thing.created");
    let stale = take(&pool, &message).await;
    let_time_pass(&pool, 400.0).await;
    let holder = take(&pool, &message).await;

    log(&pool).release(&message, stale).await.unwrap();
    let after_release = log(&pool).claim(&message).await.unwrap();
    log(&pool).complete(&message, stale).await.unwrap();
    let after_completion = log(&pool).applied(&message).await.unwrap();
    log(&pool).complete(&message, holder).await.unwrap();

    assert_eq!(after_release, Claim::InFlight);
    assert!(!after_completion);
    assert!(log(&pool).applied(&message).await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_message_can_be_claimed_again(pool: PgPool) {
    let message = key(1, "thing.created");
    let token = take(&pool, &message).await;

    log(&pool).release(&message, token).await.unwrap();

    take(&pool, &message).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn releasing_never_forgets_a_completed_message(pool: PgPool) {
    let message = key(1, "thing.created");
    let token = take(&pool, &message).await;
    log(&pool).complete(&message, token).await.unwrap();

    log(&pool).release(&message, token).await.unwrap();

    assert_eq!(log(&pool).claim(&message).await.unwrap(), Claim::Duplicate);
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_table_fails_every_operation(pool: PgPool) {
    let message = key(1, "thing.created");

    let token = Uuid::from_uuid(uuid::Uuid::from_u128(2));
    assert!(log(&pool).claim(&message).await.is_err());
    assert!(log(&pool).complete(&message, token).await.is_err());
    assert!(log(&pool).applied(&message).await.is_err());
    assert!(log(&pool).release(&message, token).await.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_expired_entries_are_purged_and_in_bounded_batches(pool: PgPool) {
    for number in 1..=3 {
        log(&pool)
            .claim(&key(number, "thing.created"))
            .await
            .unwrap();
    }
    let_time_pass(&pool, WINDOW.retention.as_secs_f64() + 1.0).await;
    log(&pool).claim(&key(4, "thing.created")).await.unwrap();

    let first = log(&pool).purge_expired(2).await.unwrap();
    let second = log(&pool).purge_expired(10).await.unwrap();
    let third = log(&pool).purge_expired(10).await.unwrap();

    assert_eq!((first, second, third), (2, 1, 0));
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM processed_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}
