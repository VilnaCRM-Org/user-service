use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::{PgPool, Row as _};
use user_domain::passkey::{PasskeyEventSink as _, PasskeyEventsFailed};
use user_infrastructure::persistence::PgPasskeyEvents;

use crate::support::{at, id};

fn message() -> OutboxMessage {
    OutboxMessage {
        id: id(1),
        topic: "user.events.v1".to_owned(),
        key: "u1".to_owned(),
        event_type: "user.passkey_registered".to_owned(),
        payload: r#"{"data":{"userId":"u1"}}"#.to_owned(),
        occurred_at: at(5),
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_appended_event_is_a_row_of_the_outbox(pool: PgPool) {
    let events = PgPasskeyEvents::new(pool.clone());

    events.append(message()).await.unwrap();

    let row = sqlx::query("SELECT topic, record_key, event_type, payload FROM outbox_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>("topic"), "user.events.v1");
    assert_eq!(row.get::<String, _>("record_key"), "u1");
    assert_eq!(
        row.get::<String, _>("event_type"),
        "user.passkey_registered"
    );
    assert_eq!(row.get::<String, _>("payload"), message().payload);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unreachable_database_fails_the_append(pool: PgPool) {
    let events = PgPasskeyEvents::new(pool.clone());
    pool.close().await;

    assert_eq!(events.append(message()).await, Err(PasskeyEventsFailed));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_database_without_the_outbox_fails_the_append(pool: PgPool) {
    sqlx::query("DROP TABLE outbox_messages")
        .execute(&pool)
        .await
        .unwrap();
    let events = PgPasskeyEvents::new(pool);

    assert_eq!(events.append(message()).await, Err(PasskeyEventsFailed));
}
