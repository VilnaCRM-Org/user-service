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
    /// `count` messages were published but not marked, because the lease on them ran out and
    /// another relay claimed them: they will be published again.
    fn lease_lost(&self, count: u64);
    /// The broker refused `count` messages: each was released and counted as an attempt.
    fn rejected(&self, count: u64);
    /// The marking of published rows failed twice.
    fn settle_failed(&self);
}

/// The counters of the relay in memory, read by the metrics endpoint.
#[derive(Debug, Default)]
pub struct CountingRelayMetrics {
    published: AtomicU64,
    failures: AtomicU64,
    lease_losses: AtomicU64,
    rejections: AtomicU64,
    settle_failures: AtomicU64,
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

    /// Messages published but not marked so far, because their lease was lost.
    #[must_use]
    pub fn lease_lost_total(&self) -> u64 {
        self.lease_losses.load(Ordering::Relaxed)
    }

    /// Messages the broker refused so far.
    #[must_use]
    pub fn rejected_total(&self) -> u64 {
        self.rejections.load(Ordering::Relaxed)
    }

    /// Markings that failed twice so far.
    #[must_use]
    pub fn settle_failed_total(&self) -> u64 {
        self.settle_failures.load(Ordering::Relaxed)
    }
}

impl RelayMetrics for CountingRelayMetrics {
    fn published(&self, count: u64) {
        self.published.fetch_add(count, Ordering::Relaxed);
    }

    fn publish_failed(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }

    fn lease_lost(&self, count: u64) {
        self.lease_losses.fetch_add(count, Ordering::Relaxed);
    }

    fn rejected(&self, count: u64) {
        self.rejections.fetch_add(count, Ordering::Relaxed);
    }

    fn settle_failed(&self) {
        self.settle_failures.fetch_add(1, Ordering::Relaxed);
    }
}

/// The reason of a publish failure in `user_service_outbox_publish_failures_total`: the broker did
/// not take the message.
pub const BROKER_REASON: &str = "broker";

/// The reason of a message that was published but not marked: the lease on it ran out and another
/// relay claimed it, so it is published again.
pub const LEASE_LOST_REASON: &str = "lease_lost";

/// The reason of a message that the broker refused: it is skipped, its attempts are counted and the
/// relay goes on with the other keys.
pub const REJECTED_REASON: &str = "rejected";

/// The reason of a marking that failed twice: the published rows stay claimed until their lease
/// runs out and are published again.
pub const SETTLE_FAILED_REASON: &str = "settle_failed";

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

    fn lease_lost(&self, count: u64) {
        for _ in 0..count {
            self.metrics.increment(
                Counter::OutboxPublishFailures,
                &[(Label::Reason, LEASE_LOST_REASON)],
            );
        }
    }

    fn rejected(&self, count: u64) {
        for _ in 0..count {
            self.metrics.increment(
                Counter::OutboxPublishFailures,
                &[(Label::Reason, REJECTED_REASON)],
            );
        }
    }

    fn settle_failed(&self) {
        self.metrics.increment(
            Counter::OutboxPublishFailures,
            &[(Label::Reason, SETTLE_FAILED_REASON)],
        );
    }
}

fn log_publish_failed(failure: MessagingError) {
    tracing::warn!(error = %failure, "the outbox relay could not publish a message");
}

fn count_of(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn log_rejected(count: usize) {
    tracing::warn!(count, "the broker refused outbox rows");
}

fn log_lease_lost(count: usize) {
    tracing::warn!(count, "published outbox rows lost their lease");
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
                RelayReport::IDLE
            },
            |report| self.account(report),
        )
    }

    /// Counts what the batch published and what failed.
    fn account(&self, report: RelayReport) -> RelayReport {
        self.ports
            .metrics
            .published(u64::try_from(report.published).unwrap_or(u64::MAX));
        self.account_skipped(&report);
        if let Some(failure) = report.failure {
            self.ports.metrics.publish_failed();
            log_publish_failed(failure);
        }
        report
    }

    /// Counts the rows that were not published and not lost to a broker outage: the ones whose
    /// lease ran out, the ones the broker refused and a marking that failed.
    fn account_skipped(&self, report: &RelayReport) {
        self.account_lease_lost(report.unmarked);
        self.account_rejected(report.rejected);
        if report.settle_failed {
            self.ports.metrics.settle_failed();
        }
    }

    fn account_lease_lost(&self, count: usize) {
        if count > 0 {
            self.ports.metrics.lease_lost(count_of(count));
            log_lease_lost(count);
        }
    }

    fn account_rejected(&self, count: usize) {
        if count > 0 {
            self.ports.metrics.rejected(count_of(count));
            log_rejected(count);
        }
    }

    /// How long to wait after `report`: not at all after a batch that published something and
    /// failed nowhere. A batch holds one message per key, so a key with several pending messages
    /// needs one round for each, and the next round must not wait for the poll interval.
    const fn pause(&self, report: &RelayReport) -> Duration {
        if report.failure.is_none() && report.published > 0 {
            Duration::ZERO
        } else {
            self.settings.idle
        }
    }

    /// Relays until `stop` completes. A batch that published something is followed at once by the
    /// next one; anything else waits `idle` first, so that a broker that is down is asked once
    /// per `idle`.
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
