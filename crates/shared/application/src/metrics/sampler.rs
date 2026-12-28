//! The gauges that are read on a timer: the backlog of the outbox and the backlogs of the
//! consumer.
//!
//! A sample that cannot read the database or the broker keeps the last values of its gauges and
//! logs a warning, so a scrape never blocks on either.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use shared_domain::port::sampling::{
    BacklogUnavailable, ConsumerBacklogProbe, ConsumerBacklogUnavailable, OutboxBacklogProbe,
};
use shared_domain::{Clock, Gauge, Metrics};

/// How often the gauges are sampled.
pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(15);

/// The probe of the consumer backlogs and the clock that dates its last full answer.
type Consumer = (Arc<dyn ConsumerBacklogProbe>, Arc<dyn Clock>);

/// Reads the probes and sets the gauges.
#[derive(Debug)]
pub struct Sampler {
    metrics: Arc<dyn Metrics>,
    outbox: Option<Arc<dyn OutboxBacklogProbe>>,
    consumer: Option<Consumer>,
    interval: Duration,
}

fn log_unreadable(error: BacklogUnavailable) {
    tracing::warn!(error = %error, "the backlog gauges keep their last values");
}

fn log_broker_unreadable(error: ConsumerBacklogUnavailable) {
    tracing::warn!(error = %error, "a consumer backlog gauge keeps its last value");
}

/// A count as a gauge value; a count above `u32::MAX` reads as `u32::MAX`.
fn gauge_of(count: u64) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

impl Sampler {
    /// A sampler that writes to `metrics` every `interval` and samples nothing yet.
    #[must_use]
    pub fn new(metrics: Arc<dyn Metrics>, interval: Duration) -> Self {
        Self {
            metrics,
            outbox: None,
            consumer: None,
            interval,
        }
    }

    /// The same sampler, also reading the outbox gauges from `probe`.
    #[must_use]
    pub fn with_outbox(mut self, probe: Arc<dyn OutboxBacklogProbe>) -> Self {
        self.outbox = Some(probe);
        self
    }

    /// The same sampler, also reading the consumer lag and the dead letters from `probe`, and
    /// noting by `clock` when it last read both.
    #[must_use]
    pub fn with_consumer_backlog(
        mut self,
        probe: Arc<dyn ConsumerBacklogProbe>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        self.consumer = Some((probe, clock));
        self
    }

    /// Sets every gauge of the probes that the sampler holds.
    pub async fn sample(&self) {
        if let Some(probe) = &self.outbox {
            self.sample_outbox(probe.as_ref()).await;
        }
        if let Some((probe, clock)) = &self.consumer {
            self.sample_consumer(probe.as_ref(), clock.as_ref()).await;
        }
    }

    async fn sample_outbox(&self, probe: &dyn OutboxBacklogProbe) {
        match probe.backlog().await {
            Ok(backlog) => {
                self.metrics
                    .set(Gauge::OutboxPending, gauge_of(backlog.pending));
                self.metrics.set(
                    Gauge::OutboxOldestAgeSeconds,
                    backlog.oldest_age.as_secs_f64(),
                );
            }
            Err(error) => log_unreadable(error),
        }
    }

    /// Sets each consumer gauge that could be read; the other keeps its last value.
    async fn sample_consumer(&self, probe: &dyn ConsumerBacklogProbe, clock: &dyn Clock) {
        let backlog = probe.backlog().await;
        let read = [
            (Gauge::ConsumerLag, backlog.lag),
            (Gauge::DeadLetterMessages, backlog.dead_letters),
        ];
        for (gauge, count) in read {
            match count {
                Ok(count) => self.metrics.set(gauge, gauge_of(count)),
                Err(error) => log_broker_unreadable(error),
            }
        }
        if backlog.lag.is_ok() && backlog.dead_letters.is_ok() {
            let since_epoch = clock.now().duration_since(UNIX_EPOCH).unwrap_or_default();
            self.metrics.set(
                Gauge::ConsumerBacklogLastSuccessTimestampSeconds,
                since_epoch.as_secs_f64(),
            );
        }
    }

    /// Samples at once and then every interval until `stop` completes.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) {
        let mut stop = std::pin::pin!(stop);
        let mut ticks = tokio::time::interval(self.interval);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                () = &mut stop => return,
                _ = ticks.tick() => self.sample().await,
            }
        }
    }
}

#[cfg(test)]
mod tests;
