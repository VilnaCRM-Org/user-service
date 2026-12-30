//! The circuit breaker of the process, with its metrics and its two log lines.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use shared_domain::breaker::{Breaker, FAILURE_THRESHOLD, Permit};
use shared_domain::port::kv::KeyValueError;
use shared_domain::{Counter, Gauge, Metrics};
use tokio::time::Instant;

/// Valkey gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It was asked and failed, or took too long.
    Failed,
    /// It was not asked, because the breaker is open.
    Skipped,
}

/// The time an open breaker has been open and the uses that the database served meanwhile.
#[derive(Debug, Clone, Copy)]
struct Outage {
    since: Instant,
    served: u64,
}

#[derive(Debug, Default)]
struct State {
    breaker: Breaker,
    outage: Option<Outage>,
}

/// Lets calls to Valkey through, or not.
#[derive(Debug)]
pub struct ValkeyGuard {
    started: Instant,
    command_timeout: Duration,
    limit: Duration,
    metrics: Arc<dyn Metrics>,
    state: Mutex<State>,
}

impl ValkeyGuard {
    /// A guard with a closed breaker, for a client with these timeouts.
    ///
    /// The callers of one process open the connection one after the other, so a caller behind others
    /// could wait for the sum of their timeouts. The guard therefore ends a call after the longest
    /// time that a call which waits for nobody takes: a `PING` that fails, a new connection and the
    /// command.
    #[must_use]
    pub fn new(
        connect_timeout: Duration,
        command_timeout: Duration,
        metrics: Arc<dyn Metrics>,
    ) -> Self {
        Self {
            started: Instant::now(),
            command_timeout,
            limit: connect_timeout.saturating_add(command_timeout.saturating_mul(2)),
            metrics,
            state: Mutex::new(State::default()),
        }
    }

    /// Runs `call` against Valkey when the breaker allows it, and records how it went.
    ///
    /// # Errors
    ///
    /// [`Refused`] when Valkey gave no answer.
    pub async fn call<T, F>(&self, call: F) -> Result<T, Refused>
    where
        F: Future<Output = Result<T, KeyValueError>> + Send,
    {
        let asked = Instant::now();
        let permit = self.state().breaker.permit(self.age());
        if permit == Permit::Skip {
            return Err(Refused::Skipped);
        }
        if let Ok(Ok(value)) = tokio::time::timeout(self.limit, call).await {
            self.answered(permit);
            return Ok(value);
        }
        self.failed(permit, asked.elapsed());
        Err(Refused::Failed)
    }

    /// Notes that the database served a use in place of Valkey.
    pub(super) fn served(&self) {
        let mut state = self.state();
        if let Some(outage) = &mut state.outage {
            outage.served = outage.served.saturating_add(1);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn age(&self) -> Duration {
        self.started.elapsed()
    }

    fn answered(&self, permit: Permit) {
        let mut state = self.state();
        if !state.breaker.record_success(permit) {
            return;
        }
        self.metrics.set(Gauge::ValkeyBreakerOpen, 0.0);
        let outage = state.outage.take();
        drop(state);
        if let Some(outage) = outage {
            log_closed(outage);
        }
    }

    fn failed(&self, permit: Permit, elapsed: Duration) {
        self.metrics.increment(Counter::RateLimitStoreFailures, &[]);
        let mut state = self.state();
        if !state.breaker.record_failure(permit, self.age()) {
            return;
        }
        self.metrics.set(Gauge::ValkeyBreakerOpen, 1.0);
        state.outage = Some(Outage {
            since: Instant::now(),
            served: 0,
        });
        drop(state);
        self.metrics.increment(Counter::ValkeyBreakerOpened, &[]);
        log_opened(self.reason(elapsed));
    }

    /// Why a call that took `elapsed` failed, in the words of the client: a call that ran into one of
    /// its limits took at least as long as the shortest of them.
    fn reason(&self, elapsed: Duration) -> &'static str {
        if elapsed < self.command_timeout {
            "error"
        } else {
            "timeout"
        }
    }
}

fn log_opened(reason: &str) {
    let failures = FAILURE_THRESHOLD;
    tracing::warn!(
        reason,
        failures,
        "valkey breaker opened, the database answers"
    );
}

fn log_closed(outage: Outage) {
    let seconds_open = outage.since.elapsed().as_secs();
    let served = outage.served;
    tracing::info!(seconds_open, served, "valkey breaker closed");
}

#[cfg(test)]
mod tests;
