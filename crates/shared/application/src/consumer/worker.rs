//! The consume loop: poll, apply each message once, retry or park the ones that fail, commit.
//!
//! A batch is committed after every record of it was applied, skipped, retried or parked. A failure
//! of the log of the processed messages or of the broker while retrying or parking ends the loop
//! with an error without committing, so that the supervisor restarts the worker and the records
//! come again.

use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::consumption::{
    Claim, IncomingRecord, MessageKey, MessageSource, ProcessedMessages, ProcessedStoreError,
};
use shared_domain::port::messaging::{Heartbeat, MessagePublisher, MessagingError};
use shared_domain::value_object::uuid::Uuid;
use shared_domain::{Clock, Counter, Gauge, Label, Metrics};
use tokio::time::Instant;

use super::dead_letter::{
    attempts_of, base_topic, dead_letter_record, is_oversized, is_retry, retry_record,
    without_payload,
};
use super::handler::{ConsumedMessage, HandlerError, HandlerRegistry, MessageHandler};
use super::retry::{RetryPolicy, Verdict};

/// The longest stretch of a wait without a beat of the heartbeat.
const BEAT_EVERY: Duration = Duration::from_secs(5);

/// The least time between two looks at a message that another worker holds.
const BUSY_REST: Duration = Duration::from_secs(1);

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
    /// Where the loop counts the messages it handled and the ones it could not.
    pub metrics: Arc<dyn Metrics>,
    /// The time of the last poll and of the last handled message.
    pub clock: Arc<dyn Clock>,
}

/// What became of one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Applied, already applied or without a handler.
    Handled,
    /// Sent to the retry or the dead-letter topic.
    Failed,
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

fn log_dropped(topic: &str, record: &IncomingRecord) {
    let (source, partition, offset) = (record.topic.as_str(), record.partition, record.offset);
    let message = "the broker refused the dead letter; the message is committed past";
    tracing::error!(topic, source, partition, offset, "{message}");
}

fn log_parked(topic: &str, class: &str, attempts: u32) {
    tracing::warn!(topic, class, attempts, "message parked as a dead letter");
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
        let never = std::pin::pin!(std::future::pending::<()>());
        self.handle_batch(&records, never).await?;
        Ok(records.len())
    }

    /// Polls; a failure is logged, answered with a rest and counted as no records. A batch that
    /// cannot be read still beats: it fails every poll until an operator moves the offset, and a
    /// restart of the worker would only stall its other partitions.
    async fn poll(&self) -> Vec<IncomingRecord> {
        match self.ports.source.poll(self.settings.poll_wait).await {
            Ok(records) => {
                self.ports.heartbeat.beat();
                self.stamp(Gauge::ConsumerLastPollTimestampSeconds);
                records
            }
            Err(error) => {
                if error == MessagingError::Unreadable {
                    self.ports.heartbeat.beat();
                }
                log_poll_failed(error);
                tokio::time::sleep(self.settings.poll_wait).await;
                Vec::new()
            }
        }
    }

    /// Handles the records in order and commits those it handled: at once after one it waited
    /// for, the rest at the end. A `stop` that completes before a record or while it waits ends
    /// the batch there; the record is delivered again to the next consumer. Returns whether `stop`
    /// completed.
    ///
    /// All waits of a batch end one delay after it started, so that the next poll comes in time
    /// for the group.
    async fn handle_batch<S: Future<Output = ()>>(
        &self,
        records: &[IncomingRecord],
        mut stop: Pin<&mut S>,
    ) -> Result<bool, ConsumerError> {
        let started = Instant::now();
        let deadline = started
            .checked_add(self.settings.policy.delay)
            .unwrap_or(started);
        let mut handled = 0_usize;
        let mut committed = 0_usize;
        let mut stopped = false;
        for record in records {
            let wait = self.retry_wait(record, deadline).await?;
            stopped = self.stops_before(wait, stop.as_mut()).await;
            if stopped {
                break;
            }
            self.settle(record).await?;
            handled = handled.saturating_add(1);
            committed = self
                .commit_waited(records, committed..handled, wait)
                .await?;
        }
        self.commit(records.get(committed..handled)).await?;
        Ok(stopped)
    }

    /// Handles one record and counts it.
    async fn settle(&self, record: &IncomingRecord) -> Result<(), ConsumerError> {
        let outcome = self.handle(record).await?;
        self.account(record, outcome);
        Ok(())
    }

    /// Commits the `pending` records at once when the last of them was waited for; answers where
    /// the records without a commit start.
    async fn commit_waited(
        &self,
        records: &[IncomingRecord],
        pending: Range<usize>,
        wait: Duration,
    ) -> Result<usize, MessagingError> {
        if wait.is_zero() {
            return Ok(pending.start);
        }
        let next = pending.end;
        self.commit(records.get(pending)).await?;
        Ok(next)
    }

    /// What is left of the delay of a record of the retry topic. A message that was applied
    /// meanwhile is not waited for.
    async fn retry_wait(
        &self,
        record: &IncomingRecord,
        deadline: Instant,
    ) -> Result<Duration, ProcessedStoreError> {
        if !is_retry(record) {
            return Ok(Duration::ZERO);
        }
        let delay = self.settings.policy.delay;
        let age = record.published_at.map_or(Duration::ZERO, |published| {
            let now = self.ports.clock.now();
            now.duration_since(published).unwrap_or_default()
        });
        let left = delay
            .saturating_sub(age)
            .min(deadline.saturating_duration_since(Instant::now()));
        if left.is_zero() || self.already_applied(record).await? {
            return Ok(Duration::ZERO);
        }
        Ok(left)
    }

    async fn already_applied(&self, record: &IncomingRecord) -> Result<bool, ProcessedStoreError> {
        match ConsumedMessage::decode(record) {
            Ok(message) => self.ports.processed.applied(&message.key).await,
            Err(_) => Ok(false),
        }
    }

    /// Beats, then waits for `wait`; says whether `stop` completed first.
    async fn stops_before<S: Future<Output = ()>>(
        &self,
        wait: Duration,
        stop: Pin<&mut S>,
    ) -> bool {
        self.ports.heartbeat.beat();
        tokio::select! {
            biased;
            () = stop => true,
            () = self.wait(wait) => false,
        }
    }

    async fn commit(&self, handled: Option<&[IncomingRecord]>) -> Result<(), MessagingError> {
        match handled {
            Some(records) if !records.is_empty() => self.ports.source.commit(records).await,
            _ => Ok(()),
        }
    }

    /// Counts the record by its topic, without the suffix of the retry and dead-letter topics.
    fn account(&self, record: &IncomingRecord, outcome: Outcome) {
        let labels = [(Label::Topic, base_topic(&record.topic))];
        match outcome {
            Outcome::Handled => {
                self.ports
                    .metrics
                    .increment(Counter::ConsumerMessagesConsumed, &labels);
                self.stamp(Gauge::ConsumerLastProcessedTimestampSeconds);
            }
            Outcome::Failed => self
                .ports
                .metrics
                .increment(Counter::ConsumerMessagesFailed, &labels),
        }
    }

    /// Sets `gauge` to the time now, in seconds since the Unix epoch.
    fn stamp(&self, gauge: Gauge) {
        let seconds = self
            .ports
            .clock
            .now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        self.ports.metrics.set(gauge, seconds);
    }

    /// Runs rounds until `stop` completes. A record being handled is finished and committed first;
    /// a wait for the delay of a retry is cut short. The source is closed at the end, also after a
    /// failed round.
    ///
    /// # Errors
    ///
    /// [`ConsumerError`] of the first round that failed.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) -> Result<(), ConsumerError> {
        let ended = self.rounds(stop).await;
        self.ports.source.close().await;
        ended
    }

    async fn rounds<S: Future<Output = ()>>(&self, stop: S) -> Result<(), ConsumerError> {
        let mut stop = std::pin::pin!(stop);
        loop {
            let polled = tokio::select! {
                biased;
                () = &mut stop => return Ok(()),
                records = self.poll() => records,
            };
            if self.handle_batch(&polled, stop.as_mut()).await? {
                return Ok(());
            }
        }
    }

    /// Applies one record, or sends it to the retry or the dead-letter topic.
    async fn handle(&self, record: &IncomingRecord) -> Result<Outcome, ConsumerError> {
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
            return Ok(Outcome::Handled);
        };
        self.apply(record, failed, handler.as_ref(), &message).await
    }

    /// Claims the message, runs the handler and records the outcome.
    async fn apply(
        &self,
        record: &IncomingRecord,
        failed: u32,
        handler: &dyn MessageHandler,
        message: &ConsumedMessage,
    ) -> Result<Outcome, ConsumerError> {
        match self.ports.processed.claim(&message.key).await? {
            Claim::Duplicate => Ok(Outcome::Handled),
            Claim::InFlight => self.postpone(record, failed).await,
            Claim::Started(claim) => {
                self.run_handler(record, failed, handler, (message, claim))
                    .await
            }
        }
    }

    /// Runs the handler of a claimed message: success completes the claim, failure gives it back
    /// before the message is retried or parked.
    async fn run_handler(
        &self,
        record: &IncomingRecord,
        failed: u32,
        handler: &dyn MessageHandler,
        (message, claim): (&ConsumedMessage, Uuid),
    ) -> Result<Outcome, ConsumerError> {
        match handler.handle(message).await {
            Ok(()) => {
                self.ports.processed.complete(&message.key, claim).await?;
                Ok(Outcome::Handled)
            }
            Err(error) => {
                self.ports.processed.release(&message.key, claim).await?;
                self.fail(record, failed, &error).await
            }
        }
    }

    /// Puts a message that another worker holds back to the retry topic, with no attempt counted:
    /// its holder either applies it or lets its lease run out.
    async fn postpone(
        &self,
        record: &IncomingRecord,
        failed: u32,
    ) -> Result<Outcome, ConsumerError> {
        self.wait(BUSY_REST.saturating_sub(self.settings.policy.delay))
            .await;
        if self.requeue(record, failed).await? {
            return Ok(Outcome::Failed);
        }
        let busy = HandlerError::Transient(BUSY.to_owned());
        self.park(record, failed, busy.class(), &busy.to_string())
            .await
    }

    /// Publishes the record to the retry topic; `false` when its copy could be refused, or was.
    async fn requeue(
        &self,
        record: &IncomingRecord,
        attempts: u32,
    ) -> Result<bool, MessagingError> {
        if is_oversized(record) {
            return Ok(false);
        }
        match self
            .ports
            .publisher
            .publish(retry_record(record, attempts))
            .await
        {
            Ok(()) => Ok(true),
            Err(MessagingError::Rejected) => Ok(false),
            Err(unavailable) => Err(unavailable),
        }
    }

    /// Sends the failed record where the policy says. A retry that could be refused, or was, goes
    /// to the dead letters instead.
    async fn fail(
        &self,
        record: &IncomingRecord,
        failed: u32,
        error: &HandlerError,
    ) -> Result<Outcome, ConsumerError> {
        let attempts = match self.settings.policy.decide(failed, error) {
            Verdict::Retry { attempts } => {
                if self.requeue(record, attempts).await? {
                    return Ok(Outcome::Failed);
                }
                attempts
            }
            Verdict::DeadLetter { attempts } => attempts,
        };
        self.park(record, attempts, error.class(), &error.to_string())
            .await
    }

    /// Publishes the record to its dead-letter topic. When the broker refuses it even without its
    /// value, it never will take it: the record is logged, counted and committed past, or it
    /// would hold its partition for ever.
    async fn park(
        &self,
        record: &IncomingRecord,
        attempts: u32,
        class: &str,
        message: &str,
    ) -> Result<Outcome, ConsumerError> {
        let parked = dead_letter_record(record, attempts, class, message);
        log_parked(&parked.topic, class, attempts);
        if !is_oversized(record) {
            match self.ports.publisher.publish(parked.clone()).await {
                Ok(()) => return Ok(Outcome::Failed),
                Err(MessagingError::Rejected) => {}
                Err(unavailable) => return Err(unavailable.into()),
            }
        }
        let topic = parked.topic.clone();
        match self
            .ports
            .publisher
            .publish(without_payload(parked, record))
            .await
        {
            Ok(()) => Ok(Outcome::Failed),
            Err(MessagingError::Rejected) => {
                log_dropped(&topic, record);
                let labels = [(Label::Topic, base_topic(&record.topic))];
                self.ports
                    .metrics
                    .increment(Counter::ConsumerMessagesDropped, &labels);
                Ok(Outcome::Failed)
            }
            Err(unavailable) => Err(unavailable.into()),
        }
    }

    /// Waits for `total`, beating the heartbeat at least every [`BEAT_EVERY`].
    async fn wait(&self, total: Duration) {
        if total.is_zero() {
            return;
        }
        let beating = async {
            loop {
                tokio::time::sleep(BEAT_EVERY).await;
                self.ports.heartbeat.beat();
            }
        };
        drop(tokio::time::timeout(total, beating).await);
        self.ports.heartbeat.beat();
    }
}

#[cfg(test)]
mod tests;
