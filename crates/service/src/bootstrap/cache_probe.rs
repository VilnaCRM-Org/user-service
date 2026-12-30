//! The health of the cache: Valkey, or the database that stands in for it.

use std::sync::Arc;

use health_check_domain::{Dependency, HealthProbe};
use health_check_infrastructure::ValkeyProbe;
use shared_domain::BoxError;
use shared_domain::port::kv::{KeyValueError, KeyValueStore};
use shared_infrastructure::fallback::ValkeyGuard;

/// Any key: the answer of the standby counts and not what it holds.
const KEY: &str = "health_check";

/// Checks Valkey through the breaker, and its standby when Valkey does not answer.
///
/// An outage of Valkey alone takes no pod out of the service, because the pods serve without it. The
/// breaker reports the outage in its metrics and its log lines. A Valkey that answers but does not
/// keep what it is given still fails the check: nothing stands in for it.
#[derive(Debug)]
pub(super) struct CacheProbe {
    valkey: ValkeyProbe,
    guard: Arc<ValkeyGuard>,
    standby: Arc<dyn KeyValueStore>,
}

impl CacheProbe {
    pub(super) fn new(
        valkey: ValkeyProbe,
        guard: Arc<ValkeyGuard>,
        standby: Arc<dyn KeyValueStore>,
    ) -> Self {
        Self {
            valkey,
            guard,
            standby,
        }
    }

    async fn probe(&self) -> Result<(), BoxError> {
        if let Ok(checked) = self.guard.call_aside(self.checked()).await {
            return checked;
        }
        self.standby.get(KEY).await?;
        Ok(())
    }

    /// The check of Valkey: the outer error is that it did not answer, the inner one that it
    /// answered wrongly.
    async fn checked(&self) -> Result<Result<(), BoxError>, KeyValueError> {
        match self.valkey.check().await {
            Ok(()) => Ok(Ok(())),
            Err(error) => match error.downcast::<KeyValueError>() {
                Ok(unanswered) => Err(*unanswered),
                Err(wrong) => Ok(Err(wrong)),
            },
        }
    }
}

#[async_trait::async_trait]
impl HealthProbe for CacheProbe {
    fn dependency(&self) -> Dependency {
        Dependency::Cache
    }

    async fn check(&self) -> Result<(), BoxError> {
        self.probe().await
    }
}

#[cfg(test)]
mod tests;
