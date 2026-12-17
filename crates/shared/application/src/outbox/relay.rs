//! The relay loop: publishes the pending outbox rows until it is told to stop.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use shared_domain::port::messaging::{Heartbeat, MessagePublisher, MessagingError};
use shared_domain::port::outbox::{OutboxStore, RelayReport};
use shared_domain::{Counter, Label, Metrics};

/// Name of the counter of messages that the broker did not take.
pub const PUBLISH_FAILURES_METRIC: &str = "user_service_outbox_publish_failures_total";

/// What the relay reports about its batches.
pub trait RelayMetrics: std::fmt::Debug + Send + Sync {
    /// `count` messages were published.
    fn published(&self, count: u64);
    /// The broker did not take a message: `user_service_outbox_publish_failures_total` grows.
    fn publish_failed(&self);
}

/// The counters of the relay in memory, read by the metrics endpoint.
#[derive(Debug, Default)]
pub struct CountingRelayMetrics {
    published: AtomicU64,
    failures: AtomicU64,
}

impl CountingRelayMetrics {
    /// Messages published so far.
    #[must_use]
    pub fn published_total(&self) -> u64 {
        self.published.load(Ordering::Relaxed)
    }

    /// Failed publications so far (`user_service_outbox_publish_failures_total`).
    #[must_use]
    pub fn failures_total(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }
}

impl RelayMetrics for CountingRelayMetrics {
    fn published(&self, count: u64) {
        self.published.fetch_add(count, Ordering::Relaxed);
    }

    fn publish_failed(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }
}

/// The reason of a publish failure in `user_service_outbox_publish_failures_total`: the broker did
/// not take the message.
pub const BROKER_REASON: &str = "broker";

/// The relay reports to the registry of the catalogue, which the metrics endpoint renders.
#[derive(Debug)]
pub struct RegistryRelayMetrics {
    metrics: Arc<dyn Metrics>,
}

impl RegistryRelayMetrics {
    /// A reporter that writes to `metrics`.
    #[must_use]
    pub fn new(metrics: Arc<dyn Metrics>) -> Self {
        Self { metrics }
    }
}

impl RelayMetrics for RegistryRelayMetrics {
    /// The catalogue has no counter of published messages: the backlog gauges tell that the relay
    /// keeps up.
    fn published(&self, _count: u64) {}

    fn publish_failed(&self) {
        self.metrics.increment(
            Counter::OutboxPublishFailures,
            &[(Label::Reason, BROKER_REASON)],
        );
    }
}

fn log_publish_failed(failure: MessagingError) {
    tracing::warn!(error = %failure, "the outbox relay could not publish a message");
}

/// The collaborators of the relay.
#[derive(Debug, Clone)]
pub struct RelayPorts {
    /// The outbox.
    pub store: Arc<dyn OutboxStore>,
    /// The broker.
    pub publisher: Arc<dyn MessagePublisher>,
    /// Where the relay reports its batches.
    pub metrics: Arc<dyn RelayMetrics>,
    /// The liveness mark, beaten once per round.
    pub heartbeat: Arc<dyn Heartbeat>,
}

/// How the relay paces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelaySettings {
    /// Rows taken per round.
    pub batch: u32,
    /// How long to wait when a round found nothing to do or failed.
    pub idle: Duration,
}

/// Publishes the pending rows of the outbox in batches.
#[derive(Debug)]
pub struct OutboxRelay {
    ports: RelayPorts,
    settings: RelaySettings,
}

impl OutboxRelay {
    /// A relay over `ports`, paced by `settings`.
    #[must_use]
    pub const fn new(ports: RelayPorts, settings: RelaySettings) -> Self {
        Self { ports, settings }
    }

    /// One round: beats, relays one batch and reports it. A store failure counts as a failed
    /// round with nothing published.
    pub async fn run_once(&self) -> RelayReport {
        self.ports.heartbeat.beat();
        let outcome = self
            .ports
            .store
            .relay_batch(self.settings.batch, self.ports.publisher.as_ref())
            .await;
        outcome.map_or_else(
            |error| {
                tracing::warn!(error = %error, "the outbox relay could not read the outbox");
                RelayReport {
                    published: 0,
                    failure: None,
                }
            },
            |report| self.account(report),
        )
    }

    /// Counts what the batch published and what failed.
    fn account(&self, report: RelayReport) -> RelayReport {
        self.ports
            .metrics
            .published(u64::try_from(report.published).unwrap_or(u64::MAX));
        if let Some(failure) = report.failure {
            self.ports.metrics.publish_failed();
            log_publish_failed(failure);
        }
        report
    }

    /// How long to wait after `report`: not at all after a full batch that went through.
    fn pause(&self, report: &RelayReport) -> Duration {
        let full = u32::try_from(report.published).is_ok_and(|count| count >= self.settings.batch);
        if report.failure.is_none() && full {
            Duration::ZERO
        } else {
            self.settings.idle
        }
    }

    /// Relays until `stop` completes. A full batch is followed at once by the next one; anything
    /// else waits `idle` first, so that a broker that is down is asked once per `idle`.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) {
        let mut stop = std::pin::pin!(stop);
        loop {
            let report = self.run_once().await;
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = tokio::time::sleep(self.pause(&report)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
