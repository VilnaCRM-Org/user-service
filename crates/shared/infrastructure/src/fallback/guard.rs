//! The circuit breaker of one server, with its metrics and its two log lines.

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
    /// How many breakers of the process are open.
    open: Arc<Mutex<u32>>,
}

/// One call to Valkey. A caller that goes away drops it: when it had already waited for the time of a
/// command, that is a failure of Valkey like any other.
struct Asked<'guard> {
    guard: &'guard ValkeyGuard,
    permit: Permit,
    since: Instant,
    decides: bool,
    ended: bool,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        let waited = self.since.elapsed();
        if !self.ended && waited >= self.guard.command_timeout {
            self.guard.failed(self, waited);
        }
    }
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
            open: Arc::default(),
        }
    }

    /// The longest time that a call takes.
    pub(super) const fn limit(&self) -> Duration {
        self.limit
    }

    /// A guard for another server of the same process: its breaker is its own, because the answers of
    /// one server say nothing about the other. The gauge is 1 while either breaker is open.
    #[must_use]
    pub fn for_another_server(&self) -> Self {
        Self {
            started: self.started,
            command_timeout: self.command_timeout,
            limit: self.limit,
            metrics: Arc::clone(&self.metrics),
            state: Mutex::new(State::default()),
            open: Arc::clone(&self.open),
        }
    }

    /// Runs a `call` that decides a request against Valkey when the breaker allows it, and records how
    /// it went. The canary analysis stops a release at the first of these that fails.
    ///
    /// # Errors
    ///
    /// [`Refused`] when Valkey gave no answer.
    pub async fn call<T, F>(&self, call: F) -> Result<T, Refused>
    where
        F: Future<Output = Result<T, KeyValueError>> + Send,
    {
        self.run(call, true).await
    }

    /// Runs a `call` that decides no request, of the read cache or of a health check: a failure of it
    /// counts for the breaker only.
    ///
    /// # Errors
    ///
    /// [`Refused`] when Valkey gave no answer.
    pub async fn call_aside<T, F>(&self, call: F) -> Result<T, Refused>
    where
        F: Future<Output = Result<T, KeyValueError>> + Send,
    {
        self.run(call, false).await
    }

    async fn run<T, F>(&self, call: F, decides: bool) -> Result<T, Refused>
    where
        F: Future<Output = Result<T, KeyValueError>> + Send,
    {
        let permit = self.state().breaker.permit(self.age());
        if permit == Permit::Skip {
            return Err(Refused::Skipped);
        }
        let mut asked = Asked {
            guard: self,
            permit,
            since: Instant::now(),
            decides,
            ended: false,
        };
        let answer = tokio::time::timeout(self.limit, call).await;
        asked.ended = true;
        if let Ok(Ok(value)) = answer {
            self.answered(permit);
            return Ok(value);
        }
        self.failed(&asked, asked.since.elapsed());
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
        self.show_open(|open| open.saturating_sub(1));
        let outage = state.outage.take();
        drop(state);
        outage.into_iter().for_each(log_closed);
    }

    fn failed(&self, asked: &Asked<'_>, elapsed: Duration) {
        if asked.decides {
            self.metrics.increment(Counter::RateLimitStoreFailures, &[]);
        }
        let mut state = self.state();
        if !state.breaker.record_failure(asked.permit, self.age()) {
            return;
        }
        self.show_open(|open| open.saturating_add(1));
        state.outage = Some(Outage {
            since: Instant::now(),
            served: 0,
        });
        drop(state);
        self.metrics.increment(Counter::ValkeyBreakerOpened, &[]);
        log_opened(self.reason(elapsed));
    }

    /// Counts the open breakers of the process anew and sets the gauge, one breaker after the other.
    fn show_open(&self, change: impl FnOnce(u32) -> u32) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        *open = change(*open);
        let shown = if *open > 0 { 1.0 } else { 0.0 };
        self.metrics.set(Gauge::ValkeyBreakerOpen, shown);
        drop(open);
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
    tracing::warn!(reason, failures, "valkey breaker opened");
}

fn log_closed(outage: Outage) {
    let seconds_open = outage.since.elapsed().as_secs();
    let served = outage.served;
    tracing::info!(seconds_open, served, "valkey breaker closed");
}

#[cfg(test)]
mod tests;
