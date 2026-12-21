//! The mail records of a user against PostgreSQL.

use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};
use user_domain::mail_records::MailRecords as _;
use user_infrastructure::persistence::PgMailRecords;
use user_infrastructure::persistence::mail_records::{REMOVE_KEYED, REMOVE_UNKEYED};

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

async fn keyed_delivery(pool: &PgPool, number: u128, user: u128) {
    delivery(pool, number, "user.registered", "pending").await;
    sqlx::query("UPDATE mail_deliveries SET record_key = $1 WHERE event_id = $2")
        .bind(id(user).to_string())
        .bind(id(number).as_uuid())
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn keyed_and_unkeyed_records_of_the_user_go_and_the_records_of_others_stay(pool: PgPool) {
    event(&pool, 1, "user.registered", 100).await;
    event(&pool, 2, "user.registered", 200).await;
    keyed_delivery(&pool, 1, 100).await;
    keyed_delivery(&pool, 2, 200).await;
    event(&pool, 3, "user.registered", 100).await;
    event(&pool, 4, "user.registered", 200).await;
    delivery(&pool, 3, "user.registered", "pending").await;
    delivery(&pool, 4, "user.registered", "pending").await;

    let removed = PgMailRecords::new(pool.clone())
        .remove_for_user(id(100))
        .await
        .unwrap();

    assert_eq!(removed, 2);
    assert_eq!(
        remaining(&pool).await,
        vec![id(2).to_string(), id(4).to_string()]
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failure_of_the_second_statement_removes_nothing(pool: PgPool) {
    event(&pool, 1, "user.registered", 100).await;
    keyed_delivery(&pool, 1, 100).await;
    // The unkeyed statement reads the outbox, so without it that statement fails after the keyed
    // one has deleted its row.
    sqlx::query("ALTER TABLE outbox_messages RENAME TO outbox_gone")
        .execute(&pool)
        .await
        .unwrap();

    let outcome = PgMailRecords::new(pool.clone())
        .remove_for_user(id(100))
        .await;

    assert!(outcome.is_err());
    assert_eq!(remaining(&pool).await, vec![id(1).to_string()]);
}

async fn plan(pool: &PgPool, statement: &str, user: u128) -> String {
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!("EXPLAIN {statement}")))
        .bind(id(user).to_string())
        .fetch_all(pool)
        .await
        .map(|lines| lines.join("\n"))
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_removal_uses_its_indexes_and_never_scans_the_outbox(pool: PgPool) {
    sqlx::query(
        "INSERT INTO outbox_messages (id, topic, record_key, event_type, payload, occurred_at) \
         SELECT gen_random_uuid(), 'user.events.v1', 'user-' || g, 'user.registered', '{}', now() \
         FROM generate_series(1, 20000) g",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, \
         payload, next_attempt_at, created_at, updated_at, record_key) \
         SELECT gen_random_uuid(), id, event_type, 's', 'r', 'm', 'p', now(), now(), now(), \
         CASE WHEN position % 500 = 0 THEN NULL ELSE record_key END FROM outbox_messages",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE outbox_messages, mail_deliveries")
        .execute(&pool)
        .await
        .unwrap();

    let keyed = plan(&pool, REMOVE_KEYED, 100).await;
    let unkeyed = plan(&pool, REMOVE_UNKEYED, 100).await;

    assert!(keyed.contains("mail_deliveries_record_key_idx"), "{keyed}");
    assert!(
        unkeyed.contains("mail_deliveries_unkeyed_event_idx"),
        "{unkeyed}"
    );
    assert!(
        !unkeyed.contains("Seq Scan on outbox_messages"),
        "{unkeyed}"
    );
    assert!(
        !unkeyed.contains("Seq Scan on mail_deliveries"),
        "{unkeyed}"
    );
}

#[sqlx::test(migrations = false)]
async fn the_migration_copies_the_keys_of_existing_deliveries_and_reverts(pool: PgPool) {
    let before = MIGRATOR
        .iter()
        .map(|migration| migration.version)
        .filter(|version| *version < 20_271_221_010_000)
        .max()
        .unwrap();
    MIGRATOR.run_to(before, &pool).await.unwrap();
    event(&pool, 1, "user.registered", 100).await;
    delivery(&pool, 1, "user.registered", "pending").await;
    delivery(&pool, 2, "user.registered", "pending").await;

    MIGRATOR.run(&pool).await.unwrap();

    let keys: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT event_id::text, record_key FROM mail_deliveries ORDER BY event_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        keys,
        vec![
            (id(1).to_string(), Some(id(100).to_string())),
            (id(2).to_string(), None)
        ]
    );
    MIGRATOR.undo(&pool, before).await.unwrap();
    let column: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns \
         WHERE table_name = 'mail_deliveries' AND column_name = 'record_key')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!column);
}
