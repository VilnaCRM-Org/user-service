//! The log of the processed messages against PostgreSQL.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::Clock;
use shared_domain::port::consumption::{Claim, MessageKey, ProcessedMessages as _};
use shared_domain::value_object::uuid::Uuid;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::processed_messages::{
    PgProcessedMessages, ProcessedWindow,
};
use sqlx::PgPool;
use test_support::clock::FakeClock;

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

fn log(pool: &PgPool) -> (PgProcessedMessages, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::at(
        UNIX_EPOCH
            .checked_add(Duration::from_hours(498_514))
            .unwrap(),
    ));
    let shared: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    (
        PgProcessedMessages::new(pool.clone(), shared, WINDOW),
        clock,
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_new_message_is_started_and_a_second_claim_finds_it_in_flight(pool: PgPool) {
    let (log, _clock) = log(&pool);

    let first = log.claim(&key(1, "user.registered")).await.unwrap();
    let second = log.claim(&key(1, "user.registered")).await.unwrap();

    assert_eq!((first, second), (Claim::Started, Claim::InFlight));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_completed_message_is_a_duplicate_until_its_retention_ends(pool: PgPool) {
    let (log, clock) = log(&pool);
    let message = key(1, "user.registered");
    log.claim(&message).await.unwrap();
    log.complete(&message).await.unwrap();

    let within = log.claim(&message).await.unwrap();
    clock.advance(Duration::from_hours(25));
    let after = log.claim(&message).await.unwrap();

    assert_eq!((within, after), (Claim::Duplicate, Claim::Started));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_same_event_id_with_another_type_is_another_message(pool: PgPool) {
    let (log, _clock) = log(&pool);

    let registered = log.claim(&key(1, "user.registered")).await.unwrap();
    let confirmed = log.claim(&key(1, "user.confirmed")).await.unwrap();

    assert_eq!((registered, confirmed), (Claim::Started, Claim::Started));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_lease_that_ran_out_is_taken_over(pool: PgPool) {
    let (log, clock) = log(&pool);
    let message = key(1, "user.registered");
    log.claim(&message).await.unwrap();

    clock.advance(Duration::from_mins(4));
    let held = log.claim(&message).await.unwrap();
    clock.advance(Duration::from_mins(2));
    let taken = log.claim(&message).await.unwrap();

    assert_eq!((held, taken), (Claim::InFlight, Claim::Started));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_message_can_be_claimed_again(pool: PgPool) {
    let (log, _clock) = log(&pool);
    let message = key(1, "user.registered");
    log.claim(&message).await.unwrap();

    log.release(&message).await.unwrap();

    assert_eq!(log.claim(&message).await.unwrap(), Claim::Started);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn releasing_never_forgets_a_completed_message(pool: PgPool) {
    let (log, _clock) = log(&pool);
    let message = key(1, "user.registered");
    log.claim(&message).await.unwrap();
    log.complete(&message).await.unwrap();

    log.release(&message).await.unwrap();

    assert_eq!(log.claim(&message).await.unwrap(), Claim::Duplicate);
}

#[sqlx::test(migrations = false)]
async fn a_database_without_the_table_fails_every_operation(pool: PgPool) {
    let (log, _clock) = log(&pool);
    let message = key(1, "user.registered");

    assert!(log.claim(&message).await.is_err());
    assert!(log.complete(&message).await.is_err());
    assert!(log.release(&message).await.is_err());
}
