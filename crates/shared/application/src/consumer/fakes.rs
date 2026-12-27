//! In-memory doubles of the ports of the consumer, shared by its tests.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use shared_domain::port::consumption::{
    Claim, DeadLetterSource, IncomingRecord, MessageKey, MessageSource, ProcessedMessages,
    ProcessedStoreError,
};
use shared_domain::port::messaging::{Heartbeat, MessagePublisher, MessagingError, OutgoingRecord};
use shared_domain::{Counter, Gauge, Histogram, Label, Metrics};

use super::handler::{ConsumedMessage, HandlerError, MessageHandler};

pub(super) const TOPIC: &str = "user.events.v1";
pub(super) const EVENT_ID: &str = "0d1c0a52-4d0f-4d4e-9c62-4e9f1f6c1b11";

/// An envelope of `event_type` with `id`.
pub(super) fn envelope(id: &str, event_type: &str) -> Vec<u8> {
    format!(
        r#"{{"id":"{id}","type":"{event_type}","occurredAt":"2027-01-01T00:00:00Z","data":{{}}}}"#
    )
    .into_bytes()
}

/// A record of `TOPIC` with `payload` and `headers`.
pub(super) fn record(payload: Vec<u8>, headers: &[(&str, &str)]) -> IncomingRecord {
    IncomingRecord {
        topic: TOPIC.to_owned(),
        partition: 0,
        offset: 1,
        key: Some("user-1".to_owned()),
        payload,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.as_bytes().to_vec()))
            .collect(),
        published_at: None,
    }
}

/// A source that hands out the scripted polls in order, then empty polls, and records commits.
#[derive(Debug, Default)]
pub(super) struct ScriptedSource {
    polls: Mutex<VecDeque<Result<Vec<IncomingRecord>, MessagingError>>>,
    pub(super) commits: Mutex<Vec<Vec<IncomingRecord>>>,
    pub(super) fail_commit: Mutex<bool>,
    pub(super) poll_calls: AtomicUsize,
    /// How many commits there were when each poll began.
    pub(super) commits_at_poll: Mutex<Vec<usize>>,
    /// The group of the source committed nothing although the topic holds records.
    pub(super) never_committed: Mutex<bool>,
    /// The offsets of the group cannot be read.
    pub(super) fail_offsets: Mutex<bool>,
    /// The member got no partition.
    pub(super) unassigned: Mutex<bool>,
    pub(super) closed: AtomicUsize,
    /// The end of the topic; `None` is a topic whose end nothing reaches.
    pub(super) ends: Mutex<Option<Vec<(i32, i64)>>>,
    /// The end of the topic cannot be read.
    pub(super) fail_ends: Mutex<bool>,
}

impl ScriptedSource {
    pub(super) fn with(polls: Vec<Result<Vec<IncomingRecord>, MessagingError>>) -> Self {
        Self {
            polls: Mutex::new(polls.into()),
            ..Self::default()
        }
    }
}

#[async_trait::async_trait]
impl MessageSource for ScriptedSource {
    async fn poll(&self, _wait: Duration) -> Result<Vec<IncomingRecord>, MessagingError> {
        let calls = self.poll_calls.fetch_add(1, Ordering::SeqCst);
        assert!(calls < 1_000, "the loop polls without end");
        let commits = self.commits.lock().unwrap().len();
        self.commits_at_poll.lock().unwrap().push(commits);
        let scripted = self.polls.lock().unwrap().pop_front();
        if let Some(answer) = scripted {
            return answer;
        }
        tokio::task::yield_now().await;
        Ok(Vec::new())
    }

    async fn commit(&self, records: &[IncomingRecord]) -> Result<(), MessagingError> {
        if *self.fail_commit.lock().unwrap() {
            return Err(MessagingError::Unavailable);
        }
        self.commits.lock().unwrap().push(records.to_vec());
        Ok(())
    }
}

#[async_trait::async_trait]
impl DeadLetterSource for ScriptedSource {
    async fn never_committed(&self) -> Result<bool, MessagingError> {
        if *self.fail_offsets.lock().unwrap() {
            return Err(MessagingError::Unavailable);
        }
        Ok(*self.never_committed.lock().unwrap())
    }

    async fn end_offsets(&self) -> Result<Vec<(i32, i64)>, MessagingError> {
        if *self.fail_ends.lock().unwrap() {
            return Err(MessagingError::Unavailable);
        }
        Ok(self
            .ends
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| vec![(0, i64::MAX)]))
    }

    async fn assigned(&self) -> bool {
        !*self.unassigned.lock().unwrap()
    }

    async fn close(&self) {
        self.closed.fetch_add(1, Ordering::SeqCst);
    }
}

/// A publisher that records what it was given and can refuse.
#[derive(Debug, Default)]
pub(super) struct RecordingPublisher {
    pub(super) published: Mutex<Vec<OutgoingRecord>>,
    pub(super) fail: Mutex<bool>,
    /// The broker refuses every record of a topic with one of these suffixes.
    pub(super) refused: Mutex<Vec<&'static str>>,
    /// The broker refuses a value longer than this.
    pub(super) longest: Mutex<Option<usize>>,
    /// The broker goes away once it refused a record.
    pub(super) down_after_refusal: Mutex<bool>,
}

#[async_trait::async_trait]
impl MessagePublisher for RecordingPublisher {
    async fn publish(&self, record: OutgoingRecord) -> Result<(), MessagingError> {
        if *self.fail.lock().unwrap() {
            return Err(MessagingError::Unavailable);
        }
        let too_long = self
            .longest
            .lock()
            .unwrap()
            .is_some_and(|longest| record.payload.len() > longest);
        if too_long
            || self
                .refused
                .lock()
                .unwrap()
                .iter()
                .any(|suffix| record.topic.ends_with(suffix))
        {
            let gone = *self.down_after_refusal.lock().unwrap();
            *self.fail.lock().unwrap() = gone;
            return Err(MessagingError::Rejected);
        }
        self.published.lock().unwrap().push(record);
        Ok(())
    }
}

/// The log of the processed messages in memory, with one claim per key.
#[derive(Debug, Default)]
pub(super) struct MemoryLog {
    pub(super) state: Mutex<BTreeMap<(String, String), &'static str>>,
    pub(super) fail: Mutex<bool>,
}

impl MemoryLog {
    fn name(key: &MessageKey) -> (String, String) {
        (key.event_id.to_string(), key.event_type.clone())
    }

    pub(super) fn status(&self, key: &MessageKey) -> Option<&'static str> {
        self.state.lock().unwrap().get(&Self::name(key)).copied()
    }

    pub(super) fn put(&self, key: &MessageKey, status: &'static str) {
        self.state.lock().unwrap().insert(Self::name(key), status);
    }
}

#[async_trait::async_trait]
impl ProcessedMessages for MemoryLog {
    async fn claim(&self, key: &MessageKey) -> Result<Claim, ProcessedStoreError> {
        if *self.fail.lock().unwrap() {
            return Err(ProcessedStoreError);
        }
        let mut state = self.state.lock().unwrap();
        let claim = match state.get(&Self::name(key)).copied() {
            None => Claim::Started,
            Some("done") => Claim::Duplicate,
            Some(_) => Claim::InFlight,
        };
        if claim == Claim::Started {
            state.insert(Self::name(key), "processing");
        }
        drop(state);
        Ok(claim)
    }

    async fn complete(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.put(key, "done");
        Ok(())
    }

    async fn release(&self, key: &MessageKey) -> Result<(), ProcessedStoreError> {
        self.state.lock().unwrap().remove(&Self::name(key));
        Ok(())
    }
}

/// A heartbeat that counts its beats.
#[derive(Debug, Default)]
pub(super) struct CountingBeat(pub(super) AtomicUsize);

impl Heartbeat for CountingBeat {
    fn beat(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// A handler that answers the scripted results in order, then success, and counts its calls.
#[derive(Debug, Default)]
pub(super) struct ScriptedHandler {
    results: Mutex<VecDeque<Result<(), HandlerError>>>,
    pub(super) seen: Mutex<Vec<MessageKey>>,
}

impl ScriptedHandler {
    pub(super) fn answering(results: Vec<Result<(), HandlerError>>) -> Self {
        Self {
            results: Mutex::new(results.into()),
            seen: Mutex::default(),
        }
    }

    pub(super) fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl MessageHandler for ScriptedHandler {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        self.seen.lock().unwrap().push(message.key.clone());
        self.results.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
}

/// A counter and the labels it was incremented with.
pub(super) type Increment = (Counter, Vec<(Label, String)>);

/// Remembers every counter increment (with its labels) and the last value of every gauge.
#[derive(Debug, Default)]
pub(super) struct RecordedMetrics {
    pub(super) counters: Mutex<Vec<Increment>>,
    pub(super) gauges: Mutex<BTreeMap<Gauge, f64>>,
}

impl RecordedMetrics {
    /// How many times `counter` was incremented with the single label `value`.
    pub(super) fn count(&self, counter: Counter, label: Label, value: &str) -> usize {
        let wanted = vec![(label, value.to_owned())];
        self.counters
            .lock()
            .unwrap()
            .iter()
            .filter(|(seen, labels)| *seen == counter && *labels == wanted)
            .count()
    }

    /// The last value of `gauge`.
    pub(super) fn gauge(&self, gauge: Gauge) -> Option<f64> {
        self.gauges.lock().unwrap().get(&gauge).copied()
    }
}

impl Metrics for RecordedMetrics {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        let labels = labels
            .iter()
            .map(|(label, value)| (*label, (*value).to_owned()))
            .collect();
        self.counters.lock().unwrap().push((counter, labels));
    }

    fn set(&self, gauge: Gauge, value: f64) {
        self.gauges.lock().unwrap().insert(gauge, value);
    }

    fn observe(&self, _histogram: Histogram, _labels: &[(Label, &str)], _value: f64) {}
}
