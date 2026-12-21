use std::time::{Duration, SystemTime};

use shared_domain::Uuid;
use sqlx::postgres::PgPoolOptions;

use super::*;

fn message() -> OutboxMessage {
    OutboxMessage {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
        topic: "notifications".to_owned(),
        key: "user".to_owned(),
        event_type: "user.account.password_changed".to_owned(),
        payload: "{}".to_owned(),
        occurred_at: SystemTime::UNIX_EPOCH,
    }
}

#[tokio::test]
async fn an_unreachable_database_is_reported_as_the_queue_error() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
        .unwrap();

    let outcome = PgNotificationQueue::new(pool).queue(message()).await;

    assert_eq!(outcome, Err(NotificationQueueError));
}
