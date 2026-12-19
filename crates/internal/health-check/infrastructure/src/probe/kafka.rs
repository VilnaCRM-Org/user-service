//! Kafka probe.

use std::sync::Arc;

use health_check_domain::{Dependency, HealthProbe};
use shared_domain::BoxError;
use shared_infrastructure::kafka::KrafkaMetadata;

/// Checks that the Kafka cluster answers a metadata request.
#[derive(Debug, Clone)]
pub struct KafkaProbe {
    metadata: Arc<KrafkaMetadata>,
}

impl KafkaProbe {
    /// Creates a probe over the metadata check of the cluster of the service.
    #[must_use]
    pub const fn new(metadata: Arc<KrafkaMetadata>) -> Self {
        Self { metadata }
    }
}

#[async_trait::async_trait]
impl HealthProbe for KafkaProbe {
    fn dependency(&self) -> Dependency {
        Dependency::MessageBroker
    }

    async fn check(&self) -> Result<(), BoxError> {
        self.metadata.fetch().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
