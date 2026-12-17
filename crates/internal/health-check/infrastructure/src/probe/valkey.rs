//! Valkey probe.

use std::sync::Arc;
use std::time::Duration;

use health_check_domain::{Dependency, HealthProbe};
use shared_domain::BoxError;
use shared_domain::port::kv::KeyValueStore;

const KEY: &str = "health_check";
const VALUE: &str = "ok";
const TTL: Duration = Duration::from_mins(1);

/// Checks that Valkey keeps what it is given: writes a value, reads it back and compares.
#[derive(Debug, Clone)]
pub struct ValkeyProbe {
    store: Arc<dyn KeyValueStore>,
}

impl ValkeyProbe {
    /// Creates a probe over the key-value store of the service.
    #[must_use]
    pub const fn new(store: Arc<dyn KeyValueStore>) -> Self {
        Self { store }
    }

    /// Probe logic, kept out of the `#[async_trait]` body so coverage and complexity see it.
    async fn probe(&self) -> Result<(), BoxError> {
        self.store.set(KEY, VALUE, TTL).await?;
        match self.store.get(KEY).await? {
            Some(stored) if stored == VALUE => Ok(()),
            Some(_) => Err("Valkey returned a different value than the one stored".into()),
            None => Err("Valkey did not return the value that was stored".into()),
        }
    }
}

#[async_trait::async_trait]
impl HealthProbe for ValkeyProbe {
    fn dependency(&self) -> Dependency {
        Dependency::Cache
    }

    async fn check(&self) -> Result<(), BoxError> {
        self.probe().await
    }
}

#[cfg(test)]
mod tests;
