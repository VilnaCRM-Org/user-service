//! Feature flags: the keys, each a constant with its default, and the evaluators that need no
//! server.
//!
//! The port lives in the shared domain crate so that adapters can implement it. Evaluation never
//! fails: a flag server that is down or slow gives the default.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

pub use shared_domain::port::flags::FlagEvaluator;

/// A flag key with the value it takes when nothing can answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The key of the flag at the flag server.
    pub key: &'static str,
    /// The value of the flag when it is unknown or cannot be evaluated.
    pub default: bool,
}

impl Flag {
    /// A flag that is off unless a server turns it on. New behaviour ships dark, so this is the
    /// only kind the service declares.
    #[must_use]
    pub const fn off(key: &'static str) -> Self {
        Self {
            key,
            default: false,
        }
    }

    /// Whether the flag is on for `evaluator`.
    pub async fn is_on(self, evaluator: &dyn FlagEvaluator) -> bool {
        evaluator.evaluate(self.key, self.default).await
    }
}

/// The evaluator of a service without a flag server: every flag takes its default.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultFlags;

#[async_trait::async_trait]
impl FlagEvaluator for DefaultFlags {
    async fn evaluate(&self, _key: &str, default: bool) -> bool {
        default
    }

    async fn evaluate_for(&self, _key: &str, _targeting_key: &str, default: bool) -> bool {
        default
    }
}

/// Flags held in memory: a flag that was not set takes its default. Tests of every layer use it.
#[derive(Debug, Default)]
pub struct InMemoryFeatureFlags {
    values: Mutex<BTreeMap<String, bool>>,
}

impl InMemoryFeatureFlags {
    /// No flag set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the value of the flag `key`.
    pub fn set(&self, key: &str, value: bool) {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), value);
    }
}

#[async_trait::async_trait]
impl FlagEvaluator for InMemoryFeatureFlags {
    async fn evaluate(&self, key: &str, default: bool) -> bool {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .copied()
            .unwrap_or(default)
    }

    /// The flags in memory know no subjects.
    async fn evaluate_for(&self, key: &str, _targeting_key: &str, default: bool) -> bool {
        self.evaluate(key, default).await
    }
}

#[cfg(test)]
mod tests;
