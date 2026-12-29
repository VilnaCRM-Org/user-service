use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use shared_domain::port::sampling::{
    Backlog, BacklogUnavailable, ConsumerBacklog, ConsumerBacklogUnavailable, PoolUsage,
};
use shared_domain::{Counter, Histogram, Label};

use test_support::clock::FakeClock;

use super::*;

#[derive(Debug, Default)]
struct Gauges(Mutex<BTreeMap<Gauge, f64>>);

impl Gauges {
    fn get(&self, gauge: Gauge) -> Option<f64> {
        self.0.lock().unwrap().get(&gauge).copied()
    }
}

impl Metrics for Gauges {
    fn increment(&self, _counter: Counter, _labels: &[(Label, &str)]) {}

    fn set(&self, gauge: Gauge, value: f64) {
        self.0.lock().unwrap().insert(gauge, value);
    }

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}

#[derive(Debug)]
struct Pool(PoolUsage);

impl PoolProbe for Pool {
    fn usage(&self) -> PoolUsage {
        self.0
    }
}

/// Answers the backlogs in order and counts the questions.
#[derive(Debug)]
struct Backlogs {
    answers: Mutex<Vec<Result<Backlog, BacklogUnavailable>>>,
    asked: AtomicUsize,
}

impl Backlogs {
    fn answering(mut answers: Vec<Result<Backlog, BacklogUnavailable>>) -> Arc<Self> {
        answers.reverse();
        Arc::new(Self {
            answers: Mutex::new(answers),
            asked: AtomicUsize::new(0),
        })
    }
}

#[async_trait::async_trait]
impl BacklogProbe for Backlogs {
    async fn backlog(&self) -> Result<Backlog, BacklogUnavailable> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answers
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Err(BacklogUnavailable))
    }
}

fn backlog(pending: u64) -> Backlog {
    Backlog {
        outbox_pending: pending,
        outbox_oldest_age: Duration::from_millis(90_500),
        mail_pending: 4,
        mail_failed: 2,
        signup_mails_today: 3,
    }
}

fn sampler(metrics: &Arc<Gauges>) -> Sampler {
    Sampler::new(Arc::<Gauges>::clone(metrics), Duration::from_secs(15))
}

#[tokio::test]
async fn a_sampler_without_probes_sets_nothing() {
    let metrics = Arc::new(Gauges::default());

    sampler(&metrics).sample().await;

    assert!(metrics.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_pool_gauges_are_the_usage_of_the_pool() {
    let metrics = Arc::new(Gauges::default());
    let usage = PoolUsage {
        max: 10,
        open: 6,
        idle: 4,
    };

    sampler(&metrics)
        .with_pool(Arc::new(Pool(usage)))
        .sample()
        .await;

    assert_eq!(metrics.get(Gauge::DbPoolMaxConnections), Some(10.0));
    assert_eq!(metrics.get(Gauge::DbPoolOpenConnections), Some(6.0));
    assert_eq!(metrics.get(Gauge::DbPoolIdleConnections), Some(4.0));
    assert_eq!(metrics.get(Gauge::DbPoolInUseConnections), Some(2.0));
    assert_eq!(metrics.get(Gauge::OutboxPending), None);
}

#[tokio::test]
async fn the_backlog_gauges_are_the_backlog() {
    let metrics = Arc::new(Gauges::default());

    sampler(&metrics)
        .with_backlog(Backlogs::answering(vec![Ok(backlog(7))]))
        .sample()
        .await;

    assert_eq!(metrics.get(Gauge::OutboxPending), Some(7.0));
    assert_eq!(metrics.get(Gauge::OutboxOldestAgeSeconds), Some(90.5));
    assert_eq!(metrics.get(Gauge::MailDeliveryBacklog), Some(4.0));
    assert_eq!(
        metrics.get(Gauge::SignupMailsToday),
        Some(3.0),
        "the sign-up mails of the day"
    );
    assert_eq!(
        metrics.get(Gauge::MailDeliveriesFailedUnacknowledged),
        Some(2.0)
    );
    assert_eq!(metrics.get(Gauge::DbPoolMaxConnections), None);
}

#[tokio::test]
async fn an_unreadable_backlog_keeps_the_last_values() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();
    let metrics = Arc::new(Gauges::default());
    let sampler = sampler(&metrics).with_backlog(Backlogs::answering(vec![
        Ok(backlog(7)),
        Err(BacklogUnavailable),
    ]));

    sampler.sample().await;
    sampler.sample().await;

    assert_eq!(metrics.get(Gauge::OutboxPending), Some(7.0));
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the backlog gauges keep their last values"
    );
    assert_eq!(
        lines[0].field("error"),
        Some("the backlog of the outbox and of the mail deliveries could not be read")
    );
}

#[tokio::test(start_paused = true)]
async fn the_loop_samples_at_once_and_every_interval_until_it_is_told_to_stop() {
    let metrics = Arc::new(Gauges::default());
    let probe = Backlogs::answering(vec![Ok(backlog(1)), Ok(backlog(2)), Ok(backlog(3))]);
    let sampler = sampler(&metrics).with_backlog(Arc::<Backlogs>::clone(&probe));

    sampler
        .run(tokio::time::sleep(Duration::from_secs(20)))
        .await;

    assert_eq!(probe.asked.load(Ordering::SeqCst), 2);
    assert_eq!(metrics.get(Gauge::OutboxPending), Some(2.0));
}

/// Answers the consumer backlog once, then fails.
#[derive(Debug)]
struct OnceThenDown(AtomicUsize);

#[async_trait::async_trait]
impl ConsumerBacklogProbe for OnceThenDown {
    async fn backlog(&self) -> ConsumerBacklog {
        let first = self.0.fetch_add(1, Ordering::SeqCst) == 0;
        ConsumerBacklog {
            lag: if first { Ok(12) } else { Ok(13) },
            dead_letters: if first {
                Ok(3)
            } else {
                Err(ConsumerBacklogUnavailable)
            },
        }
    }
}

#[tokio::test]
async fn an_unreadable_consumer_backlog_keeps_its_value_and_the_other_stays_fresh() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();
    let metrics = Arc::new(Gauges::default());
    let clock = Arc::new(FakeClock::at(
        UNIX_EPOCH.checked_add(Duration::from_secs(1000)).unwrap(),
    ));
    let sampler = sampler(&metrics).with_consumer_backlog(
        Arc::new(OnceThenDown(AtomicUsize::new(0))),
        Arc::<FakeClock>::clone(&clock),
    );

    sampler.sample().await;
    clock.advance(Duration::from_secs(15));
    sampler.sample().await;

    assert_eq!(metrics.get(Gauge::ConsumerLag), Some(13.0));
    assert_eq!(metrics.get(Gauge::DeadLetterMessages), Some(3.0));
    assert_eq!(
        metrics.get(Gauge::ConsumerBacklogLastSuccessTimestampSeconds),
        Some(1000.0)
    );
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].message,
        "a consumer backlog gauge keeps its last value"
    );
    assert_eq!(
        lines[0].field("error"),
        Some("the offsets of the consumer or dead-letter topics could not be read")
    );
}
