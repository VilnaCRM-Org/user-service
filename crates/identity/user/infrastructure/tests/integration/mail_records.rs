//! The mail records of a user against PostgreSQL.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};
use user_domain::mail_records::MailRecords as _;
use user_infrastructure::persistence::PgMailRecords;

use crate::support::id;

async fn event(pool: &PgPool, number: u128, event_type: &str, user: u128) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         VALUES ($1, 'user.events.v1', $2, $3, '{}', now())",
    )
    .bind(id(number).as_uuid())
    .bind(id(user).to_string())
    .bind(event_type)
    .execute(pool)
    .await
    .unwrap();
}

async fn delivery(pool: &PgPool, number: u128, event_type: &str, status: &str) {
    sqlx::query(
        "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, \
         payload, status, next_attempt_at, created_at, updated_at) \
         VALUES ($1, $2, $3, 'subscriber', 'role', 'message', 'sealed', $4, now(), now(), now())",
    )
    .bind(id(number.saturating_add(1000)).as_uuid())
    .bind(id(number).as_uuid())
    .bind(event_type)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

async fn remaining(pool: &PgPool) -> Vec<String> {
    sqlx::query("SELECT event_id::text AS event_id FROM mail_deliveries ORDER BY event_id")
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get("event_id").unwrap())
        .collect()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_the_records_of_the_events_of_the_user_are_removed_in_any_status(pool: PgPool) {
    event(&pool, 1, "user.registered", 100).await;
    event(&pool, 2, "user.password_reset_email_sent", 100).await;
    event(&pool, 3, "user.registered", 200).await;
    delivery(&pool, 1, "user.registered", "pending").await;
    delivery(&pool, 2, "user.password_reset_email_sent", "sent").await;
    delivery(&pool, 3, "user.registered", "pending").await;
    let records = PgMailRecords::new(pool.clone());

    let removed = records.remove_for_user(id(100)).await.unwrap();
    let again = records.remove_for_user(id(100)).await.unwrap();

    assert_eq!((removed, again), (2, 0));
    assert_eq!(remaining(&pool).await, vec![id(3).to_string()]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_record_of_the_same_event_id_under_another_type_stays(pool: PgPool) {
    event(&pool, 1, "user.registered", 100).await;
    delivery(&pool, 1, "email.change_requested", "pending").await;

    let removed = PgMailRecords::new(pool.clone())
        .remove_for_user(id(100))
        .await
        .unwrap();

    assert_eq!(removed, 0);
    assert_eq!(remaining(&pool).await.len(), 1);
}
