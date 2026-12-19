//! The account notifications queue against PostgreSQL.

use std::time::SystemTime;

use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};
use user_domain::notification::{NotificationQueue as _, NotificationQueueError};
use user_infrastructure::persistence::PgNotificationQueue;

use crate::support::id;

fn message(number: u128) -> OutboxMessage {
    OutboxMessage {
        id: id(number),
        topic: "notifications".to_owned(),
        key: id(9).to_string(),
        event_type: "user.account.password_changed".to_owned(),
        payload: "{}".to_owned(),
        occurred_at: SystemTime::UNIX_EPOCH,
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_notification_is_queued_once_however_often_it_is_queued(pool: PgPool) {
    let queue = PgNotificationQueue::new(pool.clone());

    queue.queue(message(1)).await.unwrap();
    queue.queue(message(1)).await.unwrap();

    let rows = sqlx::query(
        "SELECT topic, record_key, published_at IS NULL AS pending FROM outbox_messages",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<String, _>("topic"), "notifications");
    assert_eq!(rows[0].get::<String, _>("record_key"), id(9).to_string());
    assert!(rows[0].get::<bool, _>("pending"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_outbox_that_cannot_be_written_fails_the_queue(pool: PgPool) {
    let queue = PgNotificationQueue::new(pool.clone());
    sqlx::query("DROP TABLE outbox_messages")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(queue.queue(message(1)).await, Err(NotificationQueueError));

    pool.close().await;
    assert_eq!(queue.queue(message(2)).await, Err(NotificationQueueError));
}
