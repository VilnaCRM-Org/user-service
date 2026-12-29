use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::Clock;
use shared_domain::port::sampling::{BacklogProbe as _, BacklogUnavailable, PoolProbe as _};
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::backlog::PgBacklogProbe;
use shared_infrastructure::persistence::pool::PgPoolProbe;
use sqlx::PgPool;
use test_support::clock::FakeClock;

/// Seconds after the epoch of the time the fake clock stands at.
const NOW: u64 = 2_000_000_000;

fn probe(pool: &PgPool) -> PgBacklogProbe {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(
        UNIX_EPOCH.checked_add(Duration::from_secs(NOW)).unwrap(),
    ));
    PgBacklogProbe::new(pool.clone(), clock)
}

async fn outbox_row(pool: &PgPool, number: u128, age_seconds: u64, published: bool) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at, published_at) \
         VALUES ($1, 'user.events.v1', 'key', 'user.registered', '{}', to_timestamp($2), \
         CASE WHEN $3 THEN to_timestamp($2) END)",
    )
    .bind(uuid::Uuid::from_u128(number))
    .bind(f64::from(u32::try_from(NOW.saturating_sub(age_seconds)).unwrap()))
    .bind(published)
    .execute(pool)
    .await
    .unwrap();
}

async fn mail_row(pool: &PgPool, number: u128, status: &str) {
    let reason = (status == "failed").then_some("max_attempts");
    sqlx::query(
        "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, payload, \
         status, failure_reason, next_attempt_at, created_at, updated_at) \
         VALUES ($1, $1, 'UserRegistered', 'confirmation', 'primary', 'id', 'payload', $2, $3, now(), now(), now())",
    )
    .bind(uuid::Uuid::from_u128(number))
    .bind(status)
    .bind(reason)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn empty_tables_have_no_backlog_and_no_age(pool: PgPool) {
    let backlog = probe(&pool).backlog().await.unwrap();

    assert_eq!(backlog.outbox_pending, 0);
    assert_eq!(backlog.outbox_oldest_age, Duration::ZERO);
    assert_eq!(backlog.mail_pending, 0);
    assert_eq!(backlog.mail_failed, 0);
    assert_eq!(backlog.signup_mails_today, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_unpublished_outbox_rows_count_and_the_oldest_gives_the_age(pool: PgPool) {
    outbox_row(&pool, 1, 90, false).await;
    outbox_row(&pool, 2, 30, false).await;
    outbox_row(&pool, 3, 500, true).await;

    let backlog = probe(&pool).backlog().await.unwrap();

    assert_eq!(backlog.outbox_pending, 2);
    assert_eq!(backlog.outbox_oldest_age, Duration::from_secs(90));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn mail_deliveries_count_by_pending_and_failed_and_sent_ones_not_at_all(pool: PgPool) {
    mail_row(&pool, 1, "pending").await;
    mail_row(&pool, 2, "pending").await;
    mail_row(&pool, 3, "failed").await;
    mail_row(&pool, 4, "sent").await;
    mail_row(&pool, 5, "skipped").await;

    let backlog = probe(&pool).backlog().await.unwrap();

    assert_eq!(backlog.mail_pending, 2);
    assert_eq!(backlog.mail_failed, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_signup_mails_are_those_of_the_day_of_the_clock(pool: PgPool) {
    sqlx::query(
        "INSERT INTO signup_mail_days (day, ordered) VALUES \
         ((to_timestamp($1) AT TIME ZONE 'UTC')::date, 7), \
         ((to_timestamp($1) AT TIME ZONE 'UTC')::date - 1, 90)",
    )
    .bind(f64::from(u32::try_from(NOW).unwrap()))
    .execute(&pool)
    .await
    .unwrap();

    let backlog = probe(&pool).backlog().await.unwrap();

    assert_eq!(backlog.signup_mails_today, 7);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_dated_after_the_clock_has_age_zero(pool: PgPool) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         VALUES ($1, 't', 'k', 'e', '{}', to_timestamp($2))",
    )
    .bind(uuid::Uuid::from_u128(9))
    .bind(f64::from(u32::try_from(NOW.saturating_add(60)).unwrap()))
    .execute(&pool)
    .await
    .unwrap();

    let backlog = probe(&pool).backlog().await.unwrap();

    assert_eq!(backlog.outbox_pending, 1);
    assert_eq!(backlog.outbox_oldest_age, Duration::ZERO);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_backlog(pool: PgPool) {
    let probe = probe(&pool);
    pool.close().await;

    assert_eq!(probe.backlog().await, Err(BacklogUnavailable));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_pool_probe_counts_the_connections_in_use(pool: PgPool) {
    let probe = PgPoolProbe::new(pool.clone());
    let held = pool.acquire().await.unwrap();

    let busy = probe.usage();
    drop(held);

    assert!(busy.open >= 1);
    assert!(busy.in_use() >= 1);
    assert!(busy.max >= busy.open);
}
