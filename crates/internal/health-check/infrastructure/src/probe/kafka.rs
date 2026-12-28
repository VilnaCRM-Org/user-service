//! Kafka probe: reads what the service last saw of the brokers and sends them nothing.

use std::sync::Arc;

use health_check_domain::{Dependency, HealthProbe};
use shared_domain::BoxError;
use shared_domain::port::messaging::BrokerHealth;

/// Passes while the brokers answered within the window of the broker state.
#[derive(Debug, Clone)]
pub struct KafkaProbe {
    broker: Arc<dyn BrokerHealth>,
}

impl KafkaProbe {
    /// A probe over the broker state of the service.
    #[must_use]
    pub const fn new(broker: Arc<dyn BrokerHealth>) -> Self {
        Self { broker }
    }
}

#[async_trait::async_trait]
impl HealthProbe for KafkaProbe {
    fn dependency(&self) -> Dependency {
        Dependency::MessageBroker
    }

    async fn check(&self) -> Result<(), BoxError> {
        Ok(self.broker.check()?)
    }
}

#[cfg(test)]
mod tests;
