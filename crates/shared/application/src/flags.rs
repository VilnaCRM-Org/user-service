//! Feature flags: the keys of the service, each a constant with its default, and the per-request
//! memo over the [`FlagEvaluator`] port.
//!
//! The port lives in the shared domain crate so that the in-memory fake of `test-support` can
//! implement it; evaluation never fails, a relay that is down or slow gives the default.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

pub use shared_domain::port::flags::FlagEvaluator;

/// A flag key with the value it takes when the relay cannot answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The key of the flag at the relay.
    pub key: &'static str,
    /// The value of the flag when it is unknown or cannot be evaluated.
    pub default: bool,
}

impl Flag {
    /// A flag that is off unless the relay turns it on.
    #[must_use]
    pub const fn off(key: &'static str) -> Self {
        Self {
            key,
            default: false,
        }
    }
}

/// The exposure of the service on the Kubernetes platform (`deploy/flags/{test,prod}.yaml`).
pub const K8S_EXPOSURE: Flag = Flag::off("user-service.k8s-exposure");

/// The flag of the local relay (`scripts/compose/goff/flags.yaml`) that the smoke checks read.
pub const LOCAL_SMOKE: Flag = Flag::off("local-smoke");

/// The flags of one request: a flag is evaluated at most once, then its value is remembered.
#[derive(Debug)]
pub struct RequestFlags {
    evaluator: Arc<dyn FlagEvaluator>,
    memo: Mutex<HashMap<&'static str, bool>>,
}

impl RequestFlags {
    /// The flags of a new request over `evaluator`.
    #[must_use]
    pub fn new(evaluator: Arc<dyn FlagEvaluator>) -> Self {
        Self {
            evaluator,
            memo: Mutex::new(HashMap::new()),
        }
    }

    /// Whether `flag` is on for this request.
    pub async fn is_on(&self, flag: Flag) -> bool {
        if let Some(value) = self.remembered(flag) {
            return value;
        }
        let value = self.evaluator.evaluate(flag.key, flag.default).await;
        self.memo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(flag.key, value);
        value
    }

    fn remembered(&self, flag: Flag) -> Option<bool> {
        self.memo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(flag.key)
            .copied()
    }
}

#[cfg(test)]
mod tests;
