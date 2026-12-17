//! The metadata request that proves the brokers answer: the readiness probe of Kafka.

use std::fmt;

use krafka::KafkaBuilder;
use krafka::admin::ListTopicsOptions;
use shared_domain::port::messaging::MessagingError;

use super::{Connector, Failure, KafkaSettings, timed_out};

/// Asks the cluster for its topics.
///
/// Every call connects, fetches a fresh metadata answer and lets the connection go, so that the
/// answer says what the cluster does now and not what a kept connection remembers.
pub struct KrafkaMetadata {
    connector: Connector,
}

impl fmt::Debug for KrafkaMetadata {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KrafkaMetadata")
            .finish_non_exhaustive()
    }
}

impl KrafkaMetadata {
    /// The check of the cluster of `settings`. It builds no connection: a call connects.
    #[must_use]
    pub fn new(settings: KafkaSettings) -> Self {
        Self {
            connector: Connector::new(settings),
        }
    }

    /// The check over the handles that `builder` starts; an in-memory test broker hands out
    /// builders of its own transport. Every other setting of a handle comes from `settings`.
    #[must_use]
    pub fn with_builder<B>(settings: KafkaSettings, builder: B) -> Self
    where
        B: Fn() -> KafkaBuilder + Send + Sync + 'static,
    {
        Self {
            connector: Connector::with_builder(settings, builder),
        }
    }

    /// Fetches the topics of the cluster within the request time-out.
    ///
    /// # Errors
    ///
    /// [`MessagingError::Unavailable`] when the cluster cannot be reached, refuses the
    /// credentials or does not answer in time; the reason is logged as a fixed word.
    pub async fn fetch(&self) -> Result<(), MessagingError> {
        self.list().await.map_err(|failure| failure.log("metadata"))
    }

    async fn list(&self) -> Result<(), Failure> {
        let kafka = self.connector.connect().await?;
        let timeout = self.connector.settings.request_timeout;
        tokio::time::timeout(
            timeout,
            kafka.admin().list_topics(ListTopicsOptions::default()),
        )
        .await
        .map_err(timed_out)?
        .map_err(Failure::from)
        .map(drop)
    }
}

#[cfg(test)]
mod tests;
