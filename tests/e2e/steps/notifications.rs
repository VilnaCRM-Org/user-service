//! Steps of `account_notifications.feature`: the account notifications that the events of a
//! scenario queue for notification-service.
//!
//! The application writes the events to the outbox, and the consumer of the events topic turns
//! them into notifications. No broker runs here, so a step feeds the events that the scenario
//! wrote, in order, to the same handlers that `service consume` registers, with the switch of
//! `ACCOUNT_NOTIFICATIONS_ENABLED` on, and then reads the `notifications` rows of the outbox. A
//! second drain queues nothing new, as a redelivered event does not.

use std::sync::Arc;

use cucumber::then;
use serde_json::Value;
use service::consumers::{SubscriberPorts, registry};
use shared_application::consumer::ConsumedMessage;
use shared_domain::port::consumption::IncomingRecord;
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::object_store::FakeObjectStore;
use user_application::subscriber::account_notifications::AccountNotificationSettings;
use user_infrastructure::persistence::{PgMailRecords, PgNotificationQueue};

use crate::world::{AppWorld, base_config};

/// The topic of the account notifications.
const TOPIC: &str = "notifications";

/// Runs the events of the scenario through the subscribers, then reads the queued notifications
/// as JSON objects, in the order they were queued.
async fn queued(world: &mut AppWorld) -> Vec<Value> {
    let url = world.database_url().await;
    let mut config = base_config();
    config.database.url = url;
    let pool = connect_lazy(&config.database).expect("a lazy pool");
    let handlers = registry(&SubscriberPorts {
        store: Arc::new(FakeObjectStore::new()),
        mail_records: Arc::new(PgMailRecords::new(pool.clone())),
        metrics: Arc::new(PrometheusMetrics::new()),
        notifications: Arc::new(PgNotificationQueue::new(pool.clone())),
        account_notifications: AccountNotificationSettings {
            enabled: true,
            topic: TOPIC.to_owned(),
        },
    });
    let events: Vec<String> = sqlx::query_scalar(
        "SELECT payload FROM outbox_messages WHERE topic <> $1 ORDER BY position",
    )
    .bind(TOPIC)
    .fetch_all(&pool)
    .await
    .expect("the events are readable");
    for payload in events {
        let message = ConsumedMessage::decode(&IncomingRecord {
            topic: "user.events.v1".to_owned(),
            partition: 0,
            offset: 0,
            key: None,
            payload: payload.into_bytes(),
            headers: Vec::new(),
            published_at: None,
        })
        .expect("the outbox holds envelopes");
        if let Some(handler) = handlers.get(&message.key.event_type) {
            handler
                .handle(&message)
                .await
                .expect("the subscribers apply the event");
        }
    }
    let records: Vec<String> = sqlx::query_scalar(
        "SELECT payload FROM outbox_messages WHERE topic = $1 ORDER BY position",
    )
    .bind(TOPIC)
    .fetch_all(&pool)
    .await
    .expect("the notifications are readable");
    pool.close().await;
    records
        .iter()
        .map(|record| serde_json::from_str(record).expect("a notification is JSON"))
        .collect()
}

fn types(records: &[Value]) -> Vec<String> {
    let mut types: Vec<String> = records
        .iter()
        .map(|record| record["type"].as_str().unwrap_or_default().to_owned())
        .collect();
    types.sort();
    types
}

#[then(expr = "the queued account notifications should be {string}")]
async fn notifications_should_be(world: &mut AppWorld, expected: String) {
    let mut expected: Vec<String> = expected.split(", ").map(str::to_owned).collect();
    expected.sort();
    assert_eq!(types(&queued(world).await), expected);
}

#[then(expr = "exactly one {string} account notification should be queued")]
async fn one_notification(world: &mut AppWorld, expected: String) {
    assert_eq!(types(&queued(world).await), vec![expected]);
}

#[then("no account notification should be queued")]
async fn no_notification(world: &mut AppWorld) {
    assert_eq!(types(&queued(world).await), Vec::<String>::new());
}

#[then(expr = "every queued account notification should be addressed to user {string}")]
async fn addressed_to(world: &mut AppWorld, user: String) {
    let records = queued(world).await;
    assert!(!records.is_empty(), "no notification was queued");
    assert!(records.iter().all(|record| record["userId"] == user));
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT record_key FROM outbox_messages WHERE topic = $1")
            .bind(TOPIC)
            .fetch_all(&mut world.connect().await)
            .await
            .expect("the keys are readable");
    assert!(keys.iter().all(|key| *key == user));
}

#[then(expr = "no queued account notification should contain {string}")]
async fn none_contains(world: &mut AppWorld, text: String) {
    for record in queued(world).await {
        assert!(
            !record.to_string().contains(&text),
            "a notification contains {text}"
        );
    }
}
