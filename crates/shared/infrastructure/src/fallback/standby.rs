//! What the standby is used for, and the record of every use.

use std::future::Future;
use std::sync::Arc;

use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use shared_domain::{Counter, Histogram, Label, Metrics};
use tokio::time::Instant;

use super::guard::ValkeyGuard;
use crate::telemetry::PrometheusMetrics;

/// A store that can stand in for Valkey.
#[async_trait::async_trait]
pub trait StandbyStore: KeyValueStore {
    /// Removes `key` if it still has `value`, in one step; answers whether it did.
    async fn delete_value(&self, key: &str, value: &str) -> Result<bool, KeyValueError>;
}

/// What a store is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreUse {
    /// The buckets of the rate limiters.
    RateLimit,
    /// The failed sign-ins and their locks.
    Lockout,
    /// The wrong second-factor codes and their lock.
    SecondFactor,
    /// The states of the social sign-in.
    SocialState,
    /// The buckets of the mails that a user asks for again.
    Resend,
}

impl StoreUse {
    /// Every use.
    pub const ALL: [Self; 5] = [
        Self::RateLimit,
        Self::Lockout,
        Self::SecondFactor,
        Self::SocialState,
        Self::Resend,
    ];

    /// The use as the metrics name it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RateLimit => "rate_limit",
            Self::Lockout => "lockout",
            Self::SecondFactor => "second_factor",
            Self::SocialState => "social_state",
            Self::Resend => "resend",
        }
    }
}

const SERVED: &str = "served";
const FAILED: &str = "failed";

/// Exports every series of [`Counter::StoreFallback`] at 0, so that the first use is an increase.
pub fn declare_metrics(metrics: &PrometheusMetrics) {
    for purpose in StoreUse::ALL {
        for outcome in [SERVED, FAILED] {
            metrics.declare(
                Counter::StoreFallback,
                &[(Label::Use, purpose.name()), (Label::Outcome, outcome)],
            );
        }
    }
}

/// Records the uses that the standby gets.
#[derive(Debug, Clone)]
pub(super) struct Recorder {
    pub(super) guard: Arc<ValkeyGuard>,
    pub(super) metrics: Arc<dyn Metrics>,
}

impl Recorder {
    /// Puts a use that Valkey did not answer to the standby.
    pub(super) async fn instead<T>(
        &self,
        purpose: StoreUse,
        call: impl Future<Output = Result<T, KeyValueError>> + Send,
    ) -> Result<T, KeyValueError> {
        let started = Instant::now();
        let answer = self.beside(purpose, call).await;
        self.metrics.observe(
            Histogram::StoreFallbackTime,
            &[],
            started.elapsed().as_secs_f64(),
        );
        if answer.is_ok() {
            self.count(purpose, SERVED);
            self.guard.served();
        }
        answer
    }

    /// Asks the standby for its part of a use that Valkey answered as well. Only a failure is
    /// counted: it fails the use although Valkey is there.
    pub(super) async fn beside<T>(
        &self,
        purpose: StoreUse,
        call: impl Future<Output = Result<T, KeyValueError>> + Send,
    ) -> Result<T, KeyValueError> {
        let answer = call.await;
        if answer.is_err() {
            self.count(purpose, FAILED);
        }
        answer
    }

    fn count(&self, purpose: StoreUse, outcome: &str) {
        self.metrics.increment(
            Counter::StoreFallback,
            &[(Label::Use, purpose.name()), (Label::Outcome, outcome)],
        );
    }
}

#[cfg(test)]
mod tests;
