//! The metadata request that proves the brokers answer: the start check of the outbox relay.

use std::fmt;
use std::time::Duration;

use krafka::admin::ListTopicsOptions;
use krafka::{Kafka, KafkaBuilder};
use shared_domain::port::messaging::MessagingError;
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::{Connector, Failure, KafkaSettings, timed_out};

/// How long an answer of the brokers stands for the calls that follow it.
///
/// The client of the brokers spaces its metadata fetches by a backoff of 100 ms, so a fetch right
/// after another one would wait for it; a caller that asks many times a second is answered from
/// the last success instead, and the brokers are asked again once a second.
const ANSWER_LIFETIME: Duration = Duration::from_secs(1);

/// What the check keeps between calls.
#[derive(Default)]
struct Kept {
    /// The connection, made by the first call.
    handle: Option<Kafka>,
    /// When the brokers answered last.
    answered_at: Option<Instant>,
}

/// Asks the cluster for its topics.
///
/// The first call connects and keeps the handle, so that a repeated check pays for a connection
/// once and not on every call. A success answers the calls of the next second; after that a call
/// fetches a fresh metadata answer from the brokers. A failed call lets the handle go, so the next
/// call connects anew and a failure is never answered from the past. Calls that overlap share one
/// fetch.
pub struct KrafkaMetadata {
    connector: Connector,
    kept: Mutex<Kept>,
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
            kept: Mutex::new(Kept::default()),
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
            kept: Mutex::new(Kept::default()),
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
        let mut kept = self.kept.lock().await;
        if kept
            .answered_at
            .is_some_and(|at| at.elapsed() < ANSWER_LIFETIME)
        {
            return Ok(());
        }
        let outcome = self.ask(&mut kept).await;
        if outcome.is_err() {
            *kept = Kept::default();
        }
        drop(kept);
        outcome
    }

    /// Fetches the topics over the kept handle, which a first call makes, and notes the answer.
    async fn ask(&self, kept: &mut Kept) -> Result<(), Failure> {
        let kafka = if let Some(kafka) = kept.handle.clone() {
            kafka
        } else {
            let kafka = self.connector.connect().await?;
            kept.handle = Some(kafka.clone());
            kafka
        };
        let timeout = self.connector.settings.request_timeout;
        let listed = tokio::time::timeout(
            timeout,
            kafka.admin().list_topics(ListTopicsOptions::default()),
        )
        .await
        .map_err(timed_out)?;
        drop(kafka);
        listed.map_err(Failure::from)?;
        kept.answered_at = Some(Instant::now());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
