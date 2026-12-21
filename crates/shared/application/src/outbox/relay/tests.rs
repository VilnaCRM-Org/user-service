use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::time::SystemTime;

use shared_domain::port::messaging::{MessagingError, OutgoingRecord};
use shared_domain::port::outbox::{OutboxStoreError, ReplayError};

use rstest::rstest;
use test_support::log::LogRecorder;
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
        let asked = self.calls.fetch_add(1, Ordering::SeqCst);
        // A relay that never pauses would spin here forever; stop it so the test fails.
        assert!(
            asked < 100,
            "the relay asked the store again without a pause"
        );
        self.reports
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Ok(RelayReport::IDLE))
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
    RelayReport {
        published,
        unmarked: 0,
        failure,
        rejected: 0,
        settle_failed: false,
    }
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
    let (recorder, _guard) = LogRecorder::install();
    let store = ScriptedStore::answering(vec![Ok(report(1, Some(MessagingError::Unavailable)))]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    let outcome = relay(&store, &metrics, &beats).run_once().await;

    assert_eq!(outcome.failure, Some(MessagingError::Unavailable));
    assert_eq!(metrics.published_total(), 1);
    assert_eq!(metrics.failures_total(), 1);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the outbox relay could not publish a message"
    );
    assert_eq!(
        lines[0].field("error"),
        Some(MessagingError::Unavailable.to_string().as_str())
    );
}

#[rstest]
#[case(2, false, Duration::ZERO)]
#[case(3, false, Duration::ZERO)]
#[case(1, false, Duration::ZERO)]
#[case(0, false, Duration::from_secs(5))]
#[case(2, true, Duration::from_secs(5))]
#[case(1, true, Duration::from_secs(5))]
#[case(0, true, Duration::from_secs(5))]
fn a_batch_that_published_something_without_a_failure_is_followed_at_once(
    #[case] published: usize,
    #[case] failed: bool,
    #[case] pause: Duration,
) {
    let store = ScriptedStore::answering(Vec::new());
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );
    let failure = failed.then_some(MessagingError::Unavailable);

    let waited = relay(&store, &metrics, &beats).pause(&report(published, failure));

    assert_eq!(waited, pause);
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
async fn a_batch_that_published_is_followed_at_once_and_an_empty_one_waits() {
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

    assert_eq!(before_idle, 4);
    assert_eq!(after_idle, 5);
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

#[tokio::test]
async fn messages_published_but_not_marked_are_counted_and_logged() {
    let (recorder, _guard) = LogRecorder::install();
    let store = ScriptedStore::answering(vec![Ok(RelayReport {
        published: 1,
        unmarked: 2,
        failure: None,
        rejected: 0,
        settle_failed: false,
    })]);
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    let outcome = relay(&store, &metrics, &beats).run_once().await;

    assert_eq!(outcome.unmarked, 2);
    assert_eq!(metrics.published_total(), 1);
    assert_eq!(metrics.lease_lost_total(), 2);
    assert_eq!(metrics.failures_total(), 0);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, "published outbox rows lost their lease");
    assert_eq!(lines[0].field("count"), Some("2"));
}

#[test]
fn a_batch_that_marked_everything_reports_no_lost_lease() {
    let store = ScriptedStore::answering(Vec::new());
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    relay(&store, &metrics, &beats).account(report(2, None));

    assert_eq!(metrics.lease_lost_total(), 0);
}

#[test]
fn the_registry_reporter_counts_lost_leases_one_by_one_under_their_own_reason() {
    let seen = Arc::new(Seen::default());
    let reporter = RegistryRelayMetrics::new(Arc::<Seen>::clone(&seen));

    reporter.lease_lost(2);

    assert_eq!(
        *seen.0.lock().unwrap(),
        [
            (
                Counter::OutboxPublishFailures,
                vec![(Label::Reason, LEASE_LOST_REASON.to_owned())]
            ),
            (
                Counter::OutboxPublishFailures,
                vec![(Label::Reason, LEASE_LOST_REASON.to_owned())]
            )
        ]
    );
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

#[test]
fn rows_the_broker_refused_and_markings_that_failed_are_counted_and_logged() {
    let (recorder, _guard) = LogRecorder::install();
    let store = ScriptedStore::answering(Vec::new());
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    relay(&store, &metrics, &beats).account(RelayReport {
        published: 1,
        unmarked: 0,
        failure: None,
        rejected: 3,
        settle_failed: true,
    });

    assert_eq!(metrics.rejected_total(), 3);
    assert_eq!(metrics.settle_failed_total(), 1);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].message, "the broker refused outbox rows");
    assert_eq!(lines[0].field("count"), Some("3"));
}

#[test]
fn a_batch_without_refusals_or_marking_failures_counts_neither() {
    let store = ScriptedStore::answering(Vec::new());
    let (metrics, beats) = (
        Arc::new(CountingRelayMetrics::default()),
        Arc::new(Beats::default()),
    );

    relay(&store, &metrics, &beats).account(report(2, None));

    assert_eq!(
        (metrics.rejected_total(), metrics.settle_failed_total()),
        (0, 0)
    );
}

#[test]
fn the_registry_reporter_counts_refusals_one_by_one_and_a_failed_marking_under_their_reasons() {
    let seen = Arc::new(Seen::default());
    let reporter = RegistryRelayMetrics::new(Arc::<Seen>::clone(&seen));

    reporter.rejected(2);
    reporter.settle_failed();

    let rejected = (
        Counter::OutboxPublishFailures,
        vec![(Label::Reason, REJECTED_REASON.to_owned())],
    );
    assert_eq!(
        *seen.0.lock().unwrap(),
        [
            rejected.clone(),
            rejected,
            (
                Counter::OutboxPublishFailures,
                vec![(Label::Reason, SETTLE_FAILED_REASON.to_owned())]
            )
        ]
    );
}
