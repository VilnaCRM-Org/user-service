//! Feature-flag double.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// A flag evaluator whose flags a test sets.
///
/// An unset flag takes the default the caller passes, as an unknown flag does at the relay. A
/// double built with [`FakeFlags::failing`] is a relay that is down: every flag takes its default.
#[derive(Debug)]
pub struct FakeFlags {
    values: Mutex<BTreeMap<String, bool>>,
    failing: bool,
}

impl FakeFlags {
    /// A relay with no flag set.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            values: Mutex::new(BTreeMap::new()),
            failing: false,
        }
    }

    /// A relay that is down.
    #[must_use]
    pub const fn failing() -> Self {
        Self {
            values: Mutex::new(BTreeMap::new()),
            failing: true,
        }
    }

    /// Sets the value of `flag`.
    pub fn set(&self, flag: &str, value: bool) {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(flag.to_owned(), value);
    }

    /// The value of `flag`, or `default` when it is unset or the relay is down.
    #[must_use]
    pub fn evaluate(&self, flag: &str, default: bool) -> bool {
        if self.failing {
            return default;
        }
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(flag)
            .copied()
            .unwrap_or(default)
    }
}

impl Default for FakeFlags {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
