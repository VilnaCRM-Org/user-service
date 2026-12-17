use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::time::SystemTime;

use shared_domain::port::messaging::{MessagingError, OutgoingRecord};
use shared_domain::port::outbox::{OutboxStoreError, ReplayError};

use tokio::sync::oneshot;

use super::*;

#[derive(Debug)]
struct NoPublisher;

#[async_trait::async_trait]
impl MessagePublisher for NoPublisher {
    async fn publish(&self, _record: OutgoingRecord) -> Result<(), MessagingError> {
        Ok(())
    }
}

/// A store that answers the scripted reports in order, then an empty batch.
#[derive(Debug, Default)]
struct ScriptedStore {
    reports: Mutex<Vec<Result<RelayReport, OutboxStoreError>>>,
    calls: AtomicUsize,
}

impl ScriptedStore {
    fn answering(mut reports: Vec<Result<RelayReport, OutboxStoreError>>) -> Arc<Self> {
        reports.reverse();
        Arc::new(Self {
            reports: Mutex::new(reports),
            calls: AtomicUsize::new(0),
        })
    }
}

#[async_trait::async_trait]
impl OutboxStore for ScriptedStore {
    async fn relay_batch(
        &self,
        _limit: u32,
        _publisher: &dyn MessagePublisher,
    ) -> Result<RelayReport, OutboxStoreError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.reports
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Ok(RelayReport {
                published: 0,
                failure: None,
            }))
    }

    async fn replay(
        &self,
        _from: SystemTime,
        _to: SystemTime,
        _publisher: &dyn MessagePublisher,
    ) -> Result<u64, ReplayError> {
        Ok(0)
    }
}

#[derive(Debug, Default)]
struct Beats(AtomicUsize);

impl Heartbeat for Beats {
    fn beat(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn relay(
    store: &Arc<ScriptedStore>,
    metrics: &Arc<CountingRelayMetrics>,
    beats: &Arc<Beats>,
) -> OutboxRelay {
    let shared_store: Arc<dyn OutboxStore> = Arc::<ScriptedStore>::clone(store);
    let shared_metrics: Arc<dyn RelayMetrics> = Arc::<CountingRelayMetrics>::clone(metrics);
    let shared_beats: Arc<dyn Heartbeat> = Arc::<Beats>::clone(beats);
    OutboxRelay::new(
        RelayPorts {
            store: shared_store,
            publisher: Arc::new(NoPublisher),
            metrics: shared_metrics,
            heartbeat: shared_beats,
        },
        RelaySettings {
            batch: 2,
            idle: Duration::from_secs(5),
        },
    )
}

fn report(published: usize, failure: Option<MessagingError>) -> RelayReport {
    RelayReport { published, failure }
}

#[tokio::test]
async fn a_round_beats_and_counts_what_it_published() {
    let store = ScriptedStore::answering(vec![Ok(report(2, None))]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    let outcome = relay(&store, &metrics, &beats).run_once().await;

    assert_eq!(outcome.published, 2);
    assert_eq!(metrics.published_total(), 2);
    assert_eq!(metrics.failures_total(), 0);
    assert_eq!(beats.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failed_publication_grows_the_failure_counter_and_keeps_what_was_published() {
    let store = ScriptedStore::answering(vec![Ok(report(1, Some(MessagingError::Unavailable)))]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    let outcome = relay(&store, &metrics, &beats).run_once().await;

    assert_eq!(outcome.failure, Some(MessagingError::Unavailable));
    assert_eq!(metrics.published_total(), 1);
    assert_eq!(metrics.failures_total(), 1);
}

#[tokio::test]
async fn a_store_failure_is_a_round_with_nothing_published() {
    let store = ScriptedStore::answering(vec![Err(OutboxStoreError)]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    let outcome = relay(&store, &metrics, &beats).run_once().await;

    assert_eq!(outcome.published, 0);
    assert_eq!(metrics.published_total(), 0);
    assert_eq!(metrics.failures_total(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_full_batch_is_followed_at_once_and_an_empty_one_waits() {
    let store = ScriptedStore::answering(vec![
        Ok(report(2, None)),
        Ok(report(2, None)),
        Ok(report(1, None)),
    ]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );
    let worker = relay(&store, &metrics, &beats);
    let (stop, stopped) = oneshot::channel::<()>();

    let task = tokio::spawn(async move {
        worker
            .run(async {
                let _closed = stopped.await;
            })
            .await;
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before_idle = store.calls.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(6)).await;
    let after_idle = store.calls.load(Ordering::SeqCst);
    drop(stop);
    task.await.unwrap();

    assert_eq!(before_idle, 3);
    assert_eq!(after_idle, 4);
    assert_eq!(metrics.published_total(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_failed_round_waits_before_it_asks_again() {
    let store = ScriptedStore::answering(vec![Ok(report(2, Some(MessagingError::Unavailable)))]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );
    let worker = relay(&store, &metrics, &beats);
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        worker
            .run(async {
                let _closed = stopped.await;
            })
            .await;
    });

    tokio::time::sleep(Duration::from_secs(1)).await;
    let calls = store.calls.load(Ordering::SeqCst);
    drop(stop);
    task.await.unwrap();

    assert_eq!(calls, 1);
}

#[test]
fn the_metric_has_the_documented_name() {
    assert_eq!(
        PUBLISH_FAILURES_METRIC,
        "user_service_outbox_publish_failures_total"
    );
}

#[derive(Debug, Default)]
struct Seen(Mutex<Vec<Increment>>);

type Increment = (Counter, Vec<(Label, String)>);

impl Metrics for Seen {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        let labels = labels
            .iter()
            .map(|(label, value)| (*label, (*value).to_owned()))
            .collect();
        self.0.lock().unwrap().push((counter, labels));
    }

    fn set(&self, _gauge: shared_domain::Gauge, _value: f64) {}

    fn observe(
        &self,
        _histogram: shared_domain::Histogram,
        _labels: &[(Label, &str)],
        _value: f64,
    ) {
    }
}

#[test]
fn the_registry_reporter_counts_a_failed_publication_by_reason_and_ignores_the_rest() {
    let seen = Arc::new(Seen::default());
    let reporter = RegistryRelayMetrics::new(Arc::<Seen>::clone(&seen));

    reporter.published(5);
    assert!(seen.0.lock().unwrap().is_empty());
    reporter.publish_failed();

    assert_eq!(
        *seen.0.lock().unwrap(),
        [(
            Counter::OutboxPublishFailures,
            vec![(Label::Reason, BROKER_REASON.to_owned())]
        )]
    );
}
