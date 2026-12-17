//! The consume loop: poll, apply each message once, retry or park the ones that fail, commit.
//!
//! A batch is committed after every record of it was applied, skipped, retried or parked. A failure
//! of the log of the processed messages or of the broker while retrying or parking ends the loop
//! with an error without committing, so that the supervisor restarts the worker and the records
//! come again.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::consumption::{
    Claim, IncomingRecord, MessageKey, MessageSource, ProcessedMessages, ProcessedStoreError,
};
use shared_domain::port::messaging::{Heartbeat, MessagePublisher, MessagingError};

use super::dead_letter::{attempts_of, dead_letter_record, retry_record};
use super::handler::{ConsumedMessage, HandlerError, HandlerRegistry, MessageHandler};
use super::retry::{RetryPolicy, Verdict};

/// The longest stretch of a wait without a beat of the heartbeat.
const BEAT_EVERY: Duration = Duration::from_secs(5);

/// The class of a record that is not an envelope.
const CLASS_INVALID: &str = "invalid";

/// The reason of a message that another worker holds.
const BUSY: &str = "the message is being handled by another worker";

/// Why the loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConsumerError {
    /// The broker failed while committing or while publishing to the retry or dead-letter topic.
    #[error("the message broker failed: {0}")]
    Broker(#[from] MessagingError),
    /// The log of the processed messages failed.
    #[error("{0}")]
    Log(#[from] ProcessedStoreError),
}

/// The collaborators of the loop.
#[derive(Debug, Clone)]
pub struct ConsumerPorts {
    /// Where the records come from.
    pub source: Arc<dyn MessageSource>,
    /// Where retries and dead letters go.
    pub publisher: Arc<dyn MessagePublisher>,
    /// The log that makes a second delivery a no-op.
    pub processed: Arc<dyn ProcessedMessages>,
    /// The liveness mark, beaten once per round and during a wait.
    pub heartbeat: Arc<dyn Heartbeat>,
    /// The handlers by event type.
    pub handlers: Arc<HandlerRegistry>,
}

/// How the loop paces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumerSettings {
    /// Attempts and the wait before a retry.
    pub policy: RetryPolicy,
    /// How long one poll waits for records, and how long the loop rests after a failed poll.
    pub poll_wait: Duration,
}

/// Applies the messages of a topic once each.
#[derive(Debug)]
pub struct MessageConsumer {
    ports: ConsumerPorts,
    settings: ConsumerSettings,
}

fn log_poll_failed(error: MessagingError) {
    tracing::warn!(error = %error, "the consumer could not poll");
}

fn log_skipped(key: &MessageKey) {
    tracing::debug!(event_type = %key.event_type, "no handler for the event type; message skipped");
}

fn log_parked(topic: &str, class: &str, attempts: u32) {
    tracing::warn!(
        topic,
        class,
        attempts,
        "message parked in the dead-letter topic"
    );
}

impl MessageConsumer {
    /// A consumer over `ports`, paced by `settings`.
    #[must_use]
    pub const fn new(ports: ConsumerPorts, settings: ConsumerSettings) -> Self {
        Self { ports, settings }
    }

    /// One round: beats when the poll worked, and handles and commits what it returned. A failed
    /// poll is logged and counts as an empty round, after a rest of `poll_wait`. Returns the
    /// number of records handled.
    ///
    /// # Errors
    ///
    /// [`ConsumerError`] when the log or the broker failed in a way that the loop does not absorb.
    pub async fn run_once(&self) -> Result<usize, ConsumerError> {
        let records = self.poll().await;
        self.handle_batch(&records).await?;
        Ok(records.len())
    }

    /// Polls; a failure is logged, answered with a rest and counted as no records.
    async fn poll(&self) -> Vec<IncomingRecord> {
        match self.ports.source.poll(self.settings.poll_wait).await {
            Ok(records) => {
                self.ports.heartbeat.beat();
                records
            }
            Err(error) => {
                log_poll_failed(error);
                tokio::time::sleep(self.settings.poll_wait).await;
                Vec::new()
            }
        }
    }

    /// Handles the records in order, then commits them.
    async fn handle_batch(&self, records: &[IncomingRecord]) -> Result<(), ConsumerError> {
        if records.is_empty() {
            return Ok(());
        }
        for record in records {
            self.handle(record).await?;
        }
        Ok(self.ports.source.commit(records).await?)
    }

    /// Runs rounds until `stop` completes. A round that began is finished first.
    ///
    /// # Errors
    ///
    /// [`ConsumerError`] of the first round that failed.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) -> Result<(), ConsumerError> {
        let mut stop = std::pin::pin!(stop);
        loop {
            let polled = tokio::select! {
                biased;
                () = &mut stop => return Ok(()),
                records = self.poll() => records,
            };
            self.handle_batch(&polled).await?;
        }
    }

    /// Applies one record, or sends it to the retry or the dead-letter topic.
    async fn handle(&self, record: &IncomingRecord) -> Result<(), ConsumerError> {
        let failed = attempts_of(record);
        let message = match ConsumedMessage::decode(record) {
            Ok(message) => message,
            Err(error) => {
                let attempts = failed.saturating_add(1);
                return self
                    .park(record, attempts, CLASS_INVALID, &error.to_string())
                    .await;
            }
        };
        let Some(handler) = self.ports.handlers.get(&message.key.event_type) else {
            log_skipped(&message.key);
            return Ok(());
        };
        if failed > 0 {
            self.wait(self.settings.policy.delay).await;
        }
        self.apply(record, failed, handler.as_ref(), &message).await
    }

    /// Claims the message, runs the handler and records the outcome.
    async fn apply(
        &self,
        record: &IncomingRecord,
        failed: u32,
        handler: &dyn MessageHandler,
        message: &ConsumedMessage,
    ) -> Result<(), ConsumerError> {
        match self.ports.processed.claim(&message.key).await? {
            Claim::Duplicate => Ok(()),
            Claim::InFlight => {
                let busy = HandlerError::Transient(BUSY.to_owned());
                self.fail(record, failed, &busy).await
            }
            Claim::Started => self.run_handler(record, failed, handler, message).await,
        }
    }

    /// Runs the handler of a claimed message: success completes the claim, failure gives it back
    /// before the message is retried or parked.
    async fn run_handler(
        &self,
        record: &IncomingRecord,
        failed: u32,
        handler: &dyn MessageHandler,
        message: &ConsumedMessage,
    ) -> Result<(), ConsumerError> {
        match handler.handle(message).await {
            Ok(()) => Ok(self.ports.processed.complete(&message.key).await?),
            Err(error) => {
                self.ports.processed.release(&message.key).await?;
                self.fail(record, failed, &error).await
            }
        }
    }

    /// Sends the failed record where the policy says.
    async fn fail(
        &self,
        record: &IncomingRecord,
        failed: u32,
        error: &HandlerError,
    ) -> Result<(), ConsumerError> {
        match self.settings.policy.decide(failed, error) {
            Verdict::Retry { attempts } => Ok(self
                .ports
                .publisher
                .publish(retry_record(record, attempts))
                .await?),
            Verdict::DeadLetter { attempts } => {
                self.park(record, attempts, error.class(), &error.to_string())
                    .await
            }
        }
    }

    /// Publishes the record to its dead-letter topic.
    async fn park(
        &self,
        record: &IncomingRecord,
        attempts: u32,
        class: &str,
        message: &str,
    ) -> Result<(), ConsumerError> {
        let parked = dead_letter_record(record, attempts, class, message);
        log_parked(&parked.topic, class, attempts);
        Ok(self.ports.publisher.publish(parked).await?)
    }

    /// Waits for `total`, beating the heartbeat at least every [`BEAT_EVERY`].
    async fn wait(&self, total: Duration) {
        let mut left = total;
        while !left.is_zero() {
            let step = left.min(BEAT_EVERY);
            tokio::time::sleep(step).await;
            left = left.saturating_sub(step);
            self.ports.heartbeat.beat();
        }
    }
}

#[cfg(test)]
mod tests;
