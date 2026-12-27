use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::json;
use shared_application::consumer::{ConsumerPorts, ConsumerSettings, MessageConsumer, RetryPolicy};
use shared_domain::port::consumption::{
    Claim, IncomingRecord, MessageKey, MessageSource, ProcessedMessages, ProcessedStoreError,
};
use shared_domain::port::messaging::{Heartbeat, MessagePublisher, MessagingError, OutgoingRecord};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::port::storage::{ObjectStore, StorageError, StoredObject};
use shared_domain::{Counter, Gauge, Histogram, Label, Metrics, Uuid};
use test_support::clock::FakeClock;
use test_support::object_store::FakeObjectStore;
use user_application::subscriber::account_notifications::AccountNotificationSettings;
use user_domain::mail_records::{MailRecords, MailRecordsError};
use user_domain::notification::{NotificationQueue, NotificationQueueError};

use super::*;

const USER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const AVATAR: &str = "0123456789abcdef0123456789abcdef.webp";
const TOPIC: &str = "user.events.v1";

#[derive(Debug, Default)]
struct Queue {
    queued: Mutex<Vec<OutboxMessage>>,
}

#[async_trait::async_trait]
impl NotificationQueue for Queue {
    async fn queue(&self, message: OutboxMessage) -> Result<(), NotificationQueueError> {
        self.queued.lock().unwrap().push(message);
        Ok(())
    }
}

fn settings(enabled: bool) -> AccountNotificationSettings {
    AccountNotificationSettings {
        enabled,
        topic: "notifications".to_owned(),
    }
}

#[derive(Debug, Default)]
struct Seen(Mutex<Vec<Increment>>);

type Increment = (Counter, Vec<(Label, String)>);

impl Seen {
    fn count(&self, counter: Counter) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(c, _)| *c == counter)
            .count()
    }

    fn failed_subscribers(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(counter, _)| *counter == Counter::EventSubscriberFailures)
            .flat_map(|(_, labels)| labels.iter().map(|(_, value)| value.clone()))
            .collect()
    }
}

impl Metrics for Seen {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        self.0.lock().unwrap().push((
            counter,
            labels.iter().map(|(l, v)| (*l, (*v).to_owned())).collect(),
        ));
    }
    fn set(&self, _gauge: Gauge, _value: f64) {}
    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}

/// Remembers which records it removed; fails on demand.
#[derive(Debug, Default)]
struct Records {
    removed: Mutex<Vec<Uuid>>,
    failing: bool,
}

#[async_trait::async_trait]
impl MailRecords for Records {
    async fn remove_for_user(&self, user_id: Uuid) -> Result<u64, MailRecordsError> {
        if self.failing {
            return Err(MailRecordsError);
        }
        self.removed.lock().unwrap().push(user_id);
        Ok(1)
    }
}

/// A store that counts the deletes it is asked for.
#[derive(Debug, Default)]
struct CountingStore {
    inner: FakeObjectStore,
    deletes: AtomicUsize,
}

#[async_trait::async_trait]
impl ObjectStore for CountingStore {
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StorageError> {
        self.inner.put(key, bytes, content_type).await
    }
    async fn get(&self, key: &str) -> Result<Option<StoredObject>, StorageError> {
        self.inner.get(key).await
    }
    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.deletes.fetch_add(1, Ordering::SeqCst);
        self.inner.delete(key).await
    }
}

#[derive(Debug, Default)]
struct Log(Mutex<BTreeMap<(Uuid, String), &'static str>>);

#[async_trait::async_trait]
impl ProcessedMessages for Log {
    async fn claim(&self, key: &MessageKey) -> Result<Claim, ProcessedStoreError> {
        let mut rows = self.0.lock().unwrap();
        let entry = (key.event_id, key.event_type.clone());
        Ok(match rows.get(&entry) {
            Some(&"done") => Claim::Duplicate,
            Some(_) => Claim::InFlight,
            None => {
                rows.insert(entry, "processing");
                Claim::Started
            }
        })
    }
    async fn complete(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.0
            .lock()
            .unwrap()
            .insert((key.event_id, key.event_type.clone()), "done");
        Ok(())
    }
    async fn release(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.0
            .lock()
            .unwrap()
            .remove(&(key.event_id, key.event_type.clone()));
        Ok(())
    }
}

#[derive(Debug)]
struct Source(Mutex<Vec<IncomingRecord>>);

#[async_trait::async_trait]
impl MessageSource for Source {
    async fn poll(&self, _wait: Duration) -> Result<Vec<IncomingRecord>, MessagingError> {
        Ok(std::mem::take(&mut *self.0.lock().unwrap()))
    }
    async fn commit(&self, _records: &[IncomingRecord]) -> Result<(), MessagingError> {
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Published(Mutex<Vec<OutgoingRecord>>);

#[async_trait::async_trait]
impl MessagePublisher for Published {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        self.0.lock().unwrap().push(record);
        Ok(())
    }
}

#[derive(Debug)]
struct Beat;

impl Heartbeat for Beat {
    fn beat(&self) {}
}

fn record(event_id: u128, event_type: &str, data: &serde_json::Value) -> IncomingRecord {
    let id = Uuid::from_uuid(uuid::Uuid::from_u128(event_id));
    IncomingRecord {
        topic: TOPIC.to_owned(),
        partition: 0,
        offset: 1,
        key: Some(USER.to_owned()),
        payload: json!({
            "id": id.to_string(),
            "type": event_type,
            "occurredAt": "2027-01-01T00:00:00Z",
            "data": data,
        })
        .to_string()
        .into_bytes(),
        headers: Vec::new(),
        published_at: None,
    }
}

struct Rig {
    store: Arc<CountingStore>,
    records: Arc<Records>,
    metrics: Arc<Seen>,
    published: Arc<Published>,
    consumer: MessageConsumer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Down {
    Nothing,
    Store,
    Mail,
}

fn rig(records: Vec<IncomingRecord>, down: Down) -> Rig {
    let store = Arc::new(CountingStore {
        inner: if down == Down::Store {
            FakeObjectStore::failing()
        } else {
            FakeObjectStore::new()
        },
        ..CountingStore::default()
    });
    let mail = Arc::new(Records {
        failing: down == Down::Mail,
        ..Records::default()
    });
    let metrics = Arc::new(Seen::default());
    let published = Arc::new(Published::default());
    let handlers = registry(&SubscriberPorts {
        store: Arc::<CountingStore>::clone(&store),
        mail_records: Arc::<Records>::clone(&mail),
        metrics: Arc::<Seen>::clone(&metrics),
        notifications: Arc::new(Queue::default()),
        account_notifications: settings(true),
    });
    let consumer = MessageConsumer::new(
        ConsumerPorts {
            source: Arc::new(Source(Mutex::new(records))),
            publisher: Arc::<Published>::clone(&published),
            processed: Arc::new(Log::default()),
            heartbeat: Arc::new(Beat),
            handlers: Arc::new(handlers),
            metrics: Arc::<Seen>::clone(&metrics),
            clock: Arc::new(FakeClock::at(UNIX_EPOCH)),
        },
        ConsumerSettings {
            policy: RetryPolicy {
                max_attempts: 3,
                delay: Duration::ZERO,
            },
            poll_wait: Duration::from_millis(1),
        },
    );
    Rig {
        store,
        records: mail,
        metrics,
        published,
        consumer,
    }
}

fn deleted(event_id: u128) -> IncomingRecord {
    record(
        event_id,
        "user.deleted",
        &json!({ "userId": USER, "avatarKey": AVATAR }),
    )
}

#[test]
fn every_subscriber_of_the_service_is_registered_under_its_event_type() {
    let ports = SubscriberPorts {
        store: Arc::new(FakeObjectStore::new()),
        mail_records: Arc::new(Records::default()),
        metrics: Arc::new(Seen::default()),
        notifications: Arc::new(Queue::default()),
        account_notifications: settings(true),
    };

    let handlers = registry(&ports);

    assert_eq!(handlers.len(), 14);
    for event_type in [
        "user.updated",
        "user.password_reset_confirmed",
        "user.two_factor_enabled",
        "user.two_factor_disabled",
        "user.all_sessions_revoked",
        "oauth.social_identity_linked",
        "oauth.social_identity_unlinked",
        "user.passkey_registered",
        "user.passkey_removed",
        "user.deleted",
        "user.registered",
        "email.changed",
        "password.changed",
        "user.password_reset_requested",
    ] {
        assert!(handlers.get(event_type).is_some(), "{event_type}");
    }
    assert!(handlers.get("user.session.revoked").is_none());
}

#[tokio::test]
async fn a_deleted_user_is_consumed_twice_and_cleaned_once() {
    let rig = rig(vec![deleted(1), deleted(1)], Down::Nothing);

    rig.consumer.run_once().await.unwrap();

    assert_eq!(rig.store.deletes.load(Ordering::SeqCst), 1);
    assert_eq!(rig.records.removed.lock().unwrap().len(), 1);
    assert_eq!(rig.metrics.count(Counter::ConsumerMessagesConsumed), 2);
    assert!(rig.published.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn three_events_under_one_event_id_run_their_own_handlers() {
    let data = json!({ "userId": USER });
    let rig = rig(
        vec![
            record(7, "email.changed", &data),
            record(7, "password.changed", &data),
            record(7, "user.registered", &data),
        ],
        Down::Nothing,
    );

    rig.consumer.run_once().await.unwrap();

    assert_eq!(rig.metrics.count(Counter::UsersUpdated), 2);
    assert_eq!(rig.metrics.count(Counter::UsersRegistered), 1);
}

#[tokio::test]
async fn a_password_reset_request_grows_its_counter() {
    let rig = rig(
        vec![record(
            3,
            "user.password_reset_requested",
            &json!({ "userId": USER }),
        )],
        Down::Nothing,
    );

    rig.consumer.run_once().await.unwrap();

    assert_eq!(rig.metrics.count(Counter::PasswordResetRequests), 1);
}

#[tokio::test]
async fn a_failing_subscriber_is_counted_the_others_still_run_and_the_message_is_retried() {
    let rig = rig(vec![deleted(1)], Down::Store);

    rig.consumer.run_once().await.unwrap();

    assert_eq!(rig.metrics.failed_subscribers(), vec!["avatar_cleanup"]);
    assert_eq!(rig.records.removed.lock().unwrap().len(), 1);
    let published = rig.published.0.lock().unwrap();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].topic, "user.events.v1.retry");
}

#[tokio::test]
async fn an_event_that_no_retry_can_help_is_parked() {
    let rig = rig(
        vec![record(
            1,
            "user.deleted",
            &json!({ "userId": "nobody", "avatarKey": "../x" }),
        )],
        Down::Nothing,
    );

    rig.consumer.run_once().await.unwrap();

    let mut failed = rig.metrics.failed_subscribers();
    failed.sort();
    assert_eq!(failed, vec!["avatar_cleanup", "mail_records_cleanup"]);
    assert_eq!(
        rig.published.0.lock().unwrap()[0].topic,
        "user.events.v1.dlq"
    );
}

#[tokio::test]
async fn a_transient_failure_wins_over_a_permanent_one() {
    let rig = rig(
        vec![record(
            1,
            "user.deleted",
            &json!({ "userId": USER, "avatarKey": "../x" }),
        )],
        Down::Mail,
    );

    rig.consumer.run_once().await.unwrap();

    assert_eq!(
        rig.published.0.lock().unwrap()[0].topic,
        "user.events.v1.retry"
    );
}

#[derive(Debug)]
struct Fixed(Result<(), HandlerError>);

#[async_trait::async_trait]
impl MessageHandler for Fixed {
    async fn handle(&self, _message: &ConsumedMessage) -> Result<(), HandlerError> {
        self.0.clone()
    }
}

#[tokio::test]
async fn the_fan_out_reports_the_weightiest_failure_in_any_order() {
    let message = ConsumedMessage::decode(&record(1, "user.deleted", &json!({}))).unwrap();
    let transient = HandlerError::Transient("down".to_owned());
    let permanent = HandlerError::Permanent("bad".to_owned());
    let ok: Arc<dyn MessageHandler> = Arc::new(Fixed(Ok(())));
    let down: Arc<dyn MessageHandler> = Arc::new(Fixed(Err(transient.clone())));
    let bad: Arc<dyn MessageHandler> = Arc::new(Fixed(Err(permanent.clone())));

    let cases = [
        (vec![Arc::clone(&ok), Arc::clone(&ok)], Ok(())),
        (
            vec![Arc::clone(&bad), Arc::clone(&down)],
            Err(transient.clone()),
        ),
        (
            vec![Arc::clone(&down), Arc::clone(&bad)],
            Err(transient.clone()),
        ),
        (
            vec![Arc::clone(&ok), Arc::clone(&bad), Arc::clone(&ok)],
            Err(permanent.clone()),
        ),
        (vec![], Ok(())),
    ];
    for (handlers, expected) in cases {
        assert_eq!(FanOut::new(handlers).handle(&message).await, expected);
    }
}

#[tokio::test]
async fn a_redelivered_event_does_not_count_twice() {
    let data = json!({ "userId": USER });
    let rig = rig(
        vec![
            record(5, "user.registered", &data),
            record(5, "user.registered", &data),
        ],
        Down::Nothing,
    );

    rig.consumer.run_once().await.unwrap();

    assert_eq!(rig.metrics.count(Counter::UsersRegistered), 1);
}

/// Counts the messages it is called with.
#[derive(Debug, Default)]
struct Tally(AtomicUsize);

#[async_trait::async_trait]
impl MessageHandler for Tally {
    async fn handle(&self, _message: &ConsumedMessage) -> Result<(), HandlerError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn the_counters_run_only_when_every_other_handler_succeeded() {
    let message = ConsumedMessage::decode(&record(1, "user.deleted", &json!({}))).unwrap();
    let tally = Arc::new(Tally::default());
    let counted = |action: Result<(), HandlerError>| {
        let action: Arc<dyn MessageHandler> = Arc::new(Fixed(action));
        FanOut::new(vec![action]).counted_by(vec![Arc::<Tally>::clone(&tally)])
    };

    let failed = counted(Err(HandlerError::Transient("down".to_owned())))
        .handle(&message)
        .await;
    assert!(failed.is_err());
    assert_eq!(tally.0.load(Ordering::SeqCst), 0);

    counted(Ok(())).handle(&message).await.unwrap();
    assert_eq!(tally.0.load(Ordering::SeqCst), 1);
}
