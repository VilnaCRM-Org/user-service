//! Clock double.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use shared_domain::Clock;

/// A clock that stands still until a test advances it.
///
/// Every component that holds the clock (an `Arc<FakeClock>` behind `Arc<dyn Clock>`) sees the
/// advance, because the time lives inside the clock.
#[derive(Debug)]
pub struct FakeClock(Mutex<SystemTime>);

impl FakeClock {
    /// A clock showing `time`.
    #[must_use]
    pub const fn at(time: SystemTime) -> Self {
        Self(Mutex::new(time))
    }

    /// Moves the clock forward by `duration`; a move past the end of time leaves it where it was.
    pub fn advance(&self, duration: Duration) {
        let mut time = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *time = time.checked_add(duration).unwrap_or(*time);
    }

    /// Moves the clock forward by `minutes` minutes.
    pub fn advance_minutes(&self, minutes: u64) {
        self.advance(Duration::from_secs(minutes.saturating_mul(60)));
    }
}

impl Clock for FakeClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
