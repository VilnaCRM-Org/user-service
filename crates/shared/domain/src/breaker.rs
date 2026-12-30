//! The circuit breaker of a store that has a standby.
//!
//! After [`FAILURE_THRESHOLD`] failed calls in a row the breaker opens for [`OPEN_DURATION`]. While
//! it is open no call reaches the store. When the time has passed exactly one call is let through as
//! a probe: its answer closes the breaker, its failure opens it for another full duration.
//!
//! It is a plain state machine over the time that the caller supplies, as the time since a fixed
//! moment on a monotonic clock, so a test drives it without waiting. A probe whose result never
//! arrives (the request was cancelled) is replaced by a new one after one open duration.

use std::time::Duration;

/// How many failures in a row open the breaker.
pub const FAILURE_THRESHOLD: u32 = 5;

/// How long the breaker stays open before it lets a probe through.
pub const OPEN_DURATION: Duration = Duration::from_secs(5);

/// What the breaker allows for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permit {
    /// The breaker is closed: the call goes to the store.
    Call,
    /// The breaker was open and its time has passed: this call is the one probe.
    Probe,
    /// The breaker is open or a probe is under way: the store is not asked.
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Closed { failures: u32 },
    Open { until: Duration },
    Probing { until: Duration },
}

/// The failure count and the open interval of one store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breaker {
    state: State,
}

impl Default for Breaker {
    fn default() -> Self {
        Self::new()
    }
}

impl Breaker {
    /// A closed breaker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: State::Closed { failures: 0 },
        }
    }

    /// Asks whether a call may go to the store at `now`. [`Permit::Probe`] starts the probe: later
    /// asks are skipped until its result is recorded or one open duration has passed.
    pub const fn permit(&mut self, now: Duration) -> Permit {
        match self.state {
            State::Closed { .. } => Permit::Call,
            State::Open { until } | State::Probing { until }
                if now.as_nanos() < until.as_nanos() =>
            {
                Permit::Skip
            }
            State::Open { .. } | State::Probing { .. } => {
                self.state = State::Probing {
                    until: deadline(now),
                };
                Permit::Probe
            }
        }
    }

    /// Records that the call of `permit` was answered; `true` when that closed the breaker. A late
    /// answer to a call from before the breaker opened changes nothing.
    pub const fn record_success(&mut self, permit: Permit) -> bool {
        let closed = matches!(self.state, State::Closed { .. });
        if closed || matches!(permit, Permit::Probe) {
            self.state = State::Closed { failures: 0 };
        }
        !closed && matches!(permit, Permit::Probe)
    }

    /// Records that the call of `permit` failed at `now`; `true` when that opened the closed breaker.
    pub const fn record_failure(&mut self, permit: Permit, now: Duration) -> bool {
        match (permit, self.state) {
            (Permit::Probe, State::Probing { .. }) => {
                self.open(now);
                false
            }
            (Permit::Call, State::Closed { failures }) => {
                let failures = failures.saturating_add(1);
                self.state = State::Closed { failures };
                let opens = failures >= FAILURE_THRESHOLD;
                if opens {
                    self.open(now);
                }
                opens
            }
            _ => false,
        }
    }

    const fn open(&mut self, now: Duration) {
        self.state = State::Open {
            until: deadline(now),
        };
    }
}

const fn deadline(now: Duration) -> Duration {
    now.saturating_add(OPEN_DURATION)
}

#[cfg(test)]
mod tests;
