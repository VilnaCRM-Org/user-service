//! A broker that is down never fails a registration: the event waits in the outbox and the relay
//! publishes it, once and in order, when the broker is back.
//!
//! The outage is a fault-injecting publisher in the process; no compose container is stopped.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use shared_application::outbox::{CountingRelayMetrics, OutboxRelay, RelayPorts, RelaySettings};
use shared_domain::Clock;
use shared_domain::port::messaging::{
    HEADER_EVENT_ID, Heartbeat, MessagePublisher, MessagingError, OutgoingRecord,
};
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::persistence::outbox::PgOutboxStore;
use sqlx::PgPool;

use crate::in_process::Stack;
use crate::support::database_url;

const REGISTRATIONS: usize = 5;

/// A broker that can be switched off; it keeps what it accepted.
#[derive(Debug, Default)]
struct SwitchableBroker {
    down: AtomicBool,
    accepted: Mutex<Vec<OutgoingRecord>>,
    refusals: AtomicUsize,
}

impl SwitchableBroker {
    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    fn accepted(&self) -> Vec<OutgoingRecord> {
        self.accepted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn refusals(&self) -> usize {
        self.refusals.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl MessagePublisher for SwitchableBroker {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        if self.down.load(Ordering::SeqCst) {
            self.refusals.fetch_add(1, Ordering::SeqCst);
            return Err(MessagingError::Unavailable);
        }
        self.accepted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record);
        Ok(())
    }
}

#[derive(Debug)]
struct NoHeartbeat;

impl Heartbeat for NoHeartbeat {
    fn beat(&self) {}
}

async fn pending(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM outbox_messages WHERE published_at IS NULL")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn registrations_succeed_during_an_outage_and_every_event_is_published_after_it(
    pool: PgPool,
) {
    let url = database_url(&pool).await;
    let stack = Stack::new(&url);
    let broker = Arc::new(SwitchableBroker::default());
    broker.set_down(true);
    let metrics = Arc::new(CountingRelayMetrics::default());
    let clock: Arc<dyn Clock> = Arc::<test_support::clock::FakeClock>::clone(&stack.clock);
    let relay = OutboxRelay::new(
        RelayPorts {
            store: Arc::new(PgOutboxStore::new(pool.clone(), clock)),
            publisher: Arc::<SwitchableBroker>::clone(&broker),
            metrics: Arc::<CountingRelayMetrics>::clone(&metrics),
            heartbeat: Arc::new(NoHeartbeat),
        },
        RelaySettings {
            batch: 100,
            idle: Duration::from_millis(10),
        },
    );

    for number in 0..REGISTRATIONS {
        let reply = stack
            .post(
                "/api/users",
                json!({
                    "email": format!("outage-{number}@broker.example"),
                    "initials": "OU",
                    "password": "Granite-Lantern-3318",
                }),
            )
            .await;
        assert_eq!(reply.status, 201, "registration {number}: {}", reply.body);
    }
    let stored = pending(&pool).await;
    assert!(
        stored >= i64::try_from(REGISTRATIONS).unwrap(),
        "every registration left an event, {stored} rows"
    );

    let during = relay.run_once().await;
    assert_eq!(during.published, 0);
    assert_eq!(during.failure, Some(MessagingError::Unavailable));
    assert_eq!(pending(&pool).await, stored, "an outage loses nothing");
    assert_eq!(broker.accepted(), Vec::new());
    assert_eq!(metrics.failures_total(), 1);

    broker.set_down(false);
    let after = relay.run_once().await;
    assert_eq!(after.failure, None);
    assert_eq!(i64::try_from(after.published).unwrap(), stored);
    assert_eq!(pending(&pool).await, 0);

    let published = broker.accepted();
    assert_eq!(i64::try_from(published.len()).unwrap(), stored);
    let ids: std::collections::BTreeSet<_> = published
        .iter()
        .map(|record| {
            record
                .headers
                .iter()
                .find(|(name, _)| name == HEADER_EVENT_ID)
                .map(|(_, value)| value.clone())
                .expect("every record names its event")
        })
        .collect();
    assert_eq!(ids.len(), published.len(), "no event is published twice");
    assert_eq!(broker.refusals(), 1);

    let nothing_left = relay.run_once().await;
    assert_eq!((nothing_left.published, nothing_left.failure), (0, None));
}
