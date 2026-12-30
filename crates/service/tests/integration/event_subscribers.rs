//! The subscribers of `user.events.v1` against PostgreSQL: the log of the processed messages
//! makes a redelivery, and a worker that stalled after another took its message over, a no-op.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use service::consumers::{SubscriberPorts, registry};
use shared_application::consumer::ConsumedMessage;
use shared_domain::port::consumption::{Claim, IncomingRecord, ProcessedMessages as _};
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenKind, TokenReference};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Clock, Locale, Uuid};
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::processed_messages::{
    PgProcessedMessages, ProcessedWindow,
};
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use user_application::subscriber::account_notifications::AccountNotificationSettings;
use user_domain::confirmation::{ConfirmationToken, Registration, RegistrationStore as _};
use user_domain::user::{EventContext, Initials, User};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::{
    PgMailRecords, PgNotificationQueue, PgRegistrationStore, PgUserRepository,
};

use crate::support::no_mail_limit;

const WINDOW: ProcessedWindow = ProcessedWindow {
    lease: Duration::from_mins(5),
    retention: Duration::from_hours(24),
};

const AVATAR: &str = "0123456789abcdef0123456789abcdef.webp";

fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .unwrap()
}

fn id(number: u128) -> Uuid {
    Uuid::from_uuid(uuid::Uuid::from_u128(number))
}

fn registration(number: u128, email: &str) -> Registration {
    let user_id = id(number);
    let event_id = id(number.saturating_add(100));
    let hash = format!("{number:064x}");
    let context = EventContext {
        event_id,
        occurred_at: start(),
    };
    let user = User::register(
        user_id,
        email,
        &Initials::parse("AB").unwrap(),
        "$2y$12$hash".to_owned(),
        context,
    );
    Registration {
        user,
        consent: None,
        token: ConfirmationToken::issue(hash.clone(), user_id, email.to_owned(), start()),
        outbox: vec![OutboxMessage {
            id: event_id,
            topic: "user.events.v1".to_owned(),
            key: user_id.to_string(),
            event_type: "user.registered".to_owned(),
            payload: "{}".to_owned(),
            occurred_at: start(),
        }],
        mails: vec![MailIntent {
            key: DeliveryKey {
                event_id,
                event_type: "user.registered".to_owned(),
                subscriber: "confirmation_email".to_owned(),
                role: "recipient".to_owned(),
            },
            recipient: email.to_owned(),
            locale: Locale::En,
            template: MailTemplate::EmailConfirmation,
            subject_key: "email.confirm.subject".to_owned(),
            text_key: "email.confirm.text".to_owned(),
            variables: BTreeMap::from([(
                "confirmationUrl".to_owned(),
                "https://app.example/confirm-email?token=raw".to_owned(),
            )]),
            token: Some(TokenReference {
                kind: TokenKind::Confirmation,
                hash,
            }),
        }],
    }
}

struct Stack {
    clock: Arc<FakeClock>,
    log: PgProcessedMessages,
    store: Arc<FakeObjectStore>,
    metrics: Arc<PrometheusMetrics>,
    handlers: shared_application::consumer::HandlerRegistry,
}

fn stack(pool: &PgPool) -> Stack {
    let clock = Arc::new(FakeClock::at(start()));
    let shared: Arc<dyn Clock> = Arc::<FakeClock>::clone(&clock);
    let store = Arc::new(FakeObjectStore::new());
    let metrics = Arc::new(PrometheusMetrics::new());
    let handlers = registry(&SubscriberPorts {
        store: Arc::<FakeObjectStore>::clone(&store),
        mail_records: Arc::new(PgMailRecords::new(pool.clone())),
        metrics: Arc::<PrometheusMetrics>::clone(&metrics),
        notifications: Arc::new(PgNotificationQueue::new(pool.clone())),
        account_notifications: AccountNotificationSettings {
            enabled: true,
            topic: "notifications".to_owned(),
        },
    });
    Stack {
        log: PgProcessedMessages::new(pool.clone(), shared, WINDOW),
        clock,
        store,
        metrics,
        handlers,
    }
}

fn message(event_id: Uuid, event_type: &str, data: &Value) -> ConsumedMessage {
    ConsumedMessage::decode(&IncomingRecord {
        topic: "user.events.v1".to_owned(),
        partition: 0,
        offset: 1,
        key: None,
        payload: json!({
            "id": event_id.to_string(),
            "type": event_type,
            "occurredAt": "2027-01-01T00:00:00Z",
            "data": data,
        })
        .to_string()
        .into_bytes(),
        headers: Vec::new(),
        published_at: None,
    })
    .unwrap()
}

/// What one worker does with a message: claim it, run the handler and record the result when the
/// claim was granted. Answers what the log said about the claim.
async fn work(stack: &Stack, message: &ConsumedMessage) -> Claim {
    let claim = stack.log.claim(&message.key).await.unwrap();
    if claim == Claim::Started {
        apply(stack, message).await;
        stack.log.complete(&message.key).await.unwrap();
    }
    claim
}

async fn apply(stack: &Stack, message: &ConsumedMessage) {
    stack
        .handlers
        .get(&message.key.event_type)
        .unwrap()
        .handle(message)
        .await
        .unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "confirmation_tokens" => "SELECT COUNT(*) FROM confirmation_tokens",
        "mail_deliveries" => "SELECT COUNT(*) FROM mail_deliveries",
        "processed_messages" => "SELECT COUNT(*) FROM processed_messages",
        other => panic!("no count for {other}"),
    };
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

async fn register(pool: &PgPool, number: u128, email: &str) {
    let clock = Arc::new(FakeClock::at(start()));
    let cache = CachedUserRepository::new(
        Arc::new(PgUserRepository::new(pool.clone())),
        Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock))),
    );
    let mail = MailOutbox::new(
        Arc::new(PayloadCipher::new("integration-key")),
        "example.com",
    );
    PgRegistrationStore::new(pool.clone(), cache, mail, clock, no_mail_limit())
        .register(&registration(number, email))
        .await
        .unwrap();
}

fn registered(metrics: &PrometheusMetrics) -> bool {
    metrics
        .render()
        .lines()
        .any(|line| line == "user_service_users_registered_total 1")
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registration_whose_worker_stalls_after_takeover_leaves_one_token_and_one_mail(
    pool: PgPool,
) {
    register(&pool, 1, "ann@example.com").await;
    let stack = stack(&pool);
    let event = message(
        id(101),
        "user.registered",
        &json!({ "userId": id(1).to_string() }),
    );
    // The first worker claims the message and stalls before it records the result.
    assert_eq!(stack.log.claim(&event.key).await.unwrap(), Claim::Started);
    stack
        .clock
        .advance(WINDOW.lease.saturating_add(Duration::from_secs(1)));

    // The second worker takes the message over once the lease ran out and finishes it.
    assert_eq!(work(&stack, &event).await, Claim::Started);
    // The first worker resumes: it runs its handler and records the result too.
    apply(&stack, &event).await;
    stack.log.complete(&event.key).await.unwrap();

    assert_eq!(count(&pool, "confirmation_tokens").await, 1);
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
    assert_eq!(count(&pool, "processed_messages").await, 1);
    // Whatever delivery comes next is a no-op.
    assert_eq!(work(&stack, &event).await, Claim::Duplicate);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_deleted_user_consumed_twice_is_cleaned_once_with_one_processed_row(pool: PgPool) {
    register(&pool, 1, "ann@example.com").await;
    register(&pool, 2, "bob@example.com").await;
    let stack = stack(&pool);
    stack
        .store
        .put_now(AVATAR, b"image".to_vec(), "image/webp")
        .unwrap();
    let deleted = message(
        id(300),
        "user.deleted",
        &json!({ "userId": id(1).to_string(), "avatarKey": AVATAR }),
    );

    let first = work(&stack, &deleted).await;
    // The avatar comes back under the same key; the second delivery must not delete it again.
    stack
        .store
        .put_now(AVATAR, b"image".to_vec(), "image/webp")
        .unwrap();
    let second = work(&stack, &deleted).await;

    assert_eq!((first, second), (Claim::Started, Claim::Duplicate));
    assert!(stack.store.get_now(AVATAR).unwrap().is_some());
    assert_eq!(count(&pool, "processed_messages").await, 1);
    // The records of the registration of user 1 went; those of user 2 stay.
    assert_eq!(count(&pool, "mail_deliveries").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_three_events_of_one_event_id_are_each_consumed(pool: PgPool) {
    let stack = stack(&pool);
    let data = json!({ "userId": id(1).to_string() });
    let event_id = id(500);

    for event_type in ["user.registered", "email.changed", "password.changed"] {
        let outcome = work(&stack, &message(event_id, event_type, &data)).await;
        assert_eq!(outcome, Claim::Started, "{event_type}");
    }

    assert_eq!(count(&pool, "processed_messages").await, 3);
    assert!(registered(&stack.metrics));
    assert!(
        stack
            .metrics
            .render()
            .lines()
            .any(|line| line == "user_service_users_updated_total 2")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_password_change_applied_by_two_workers_queues_one_notification(pool: PgPool) {
    let stack = stack(&pool);
    let event = message(
        id(400),
        "password.changed",
        &json!({ "userId": id(1).to_string() }),
    );

    apply(&stack, &event).await;
    apply(&stack, &event).await;

    let queued: Vec<(String, String)> = sqlx::query_as(
        "SELECT record_key, event_type FROM outbox_messages WHERE topic = 'notifications'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        queued,
        vec![(
            id(1).to_string(),
            "user.account.password_changed".to_owned()
        )]
    );
}
