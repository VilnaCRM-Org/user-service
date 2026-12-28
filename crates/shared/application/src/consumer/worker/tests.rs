use std::sync::atomic::Ordering;

use shared_domain::port::consumption::MessageKey;
use shared_domain::value_object::uuid::Uuid;
use test_support::clock::FixedClock;
use test_support::log::LogRecorder;
use tokio::sync::oneshot;

use shared_domain::port::messaging::RECORD_MAX_BYTES;

use super::*;
use crate::consumer::fakes::{
    CountingBeat, EVENT_ID, MemoryLog, RecordedMetrics, RecordingPublisher, ScriptedHandler,
    ScriptedSource, envelope, record,
};

const TYPE: &str = "thing.created";

struct Fixture {
    source: Arc<ScriptedSource>,
    publisher: Arc<RecordingPublisher>,
    log: Arc<MemoryLog>,
    beat: Arc<CountingBeat>,
    handler: Arc<ScriptedHandler>,
    metrics: Arc<RecordedMetrics>,
    consumer: MessageConsumer,
}

/// The time of the clock of the fixture, in seconds since the Unix epoch.
const NOW: u64 = 1_000;

fn fixture(
    polls: Vec<Result<Vec<IncomingRecord>, MessagingError>>,
    handler: ScriptedHandler,
) -> Fixture {
    let source = Arc::new(ScriptedSource::with(polls));
    let publisher = Arc::new(RecordingPublisher::default());
    let log = Arc::new(MemoryLog::default());
    let beat = Arc::new(CountingBeat::default());
    let handler = Arc::new(handler);
    let metrics = Arc::new(RecordedMetrics::default());
    let clock = FixedClock::at(
        std::time::UNIX_EPOCH
            .checked_add(Duration::from_secs(NOW))
            .unwrap(),
    );
    let consumer = MessageConsumer::new(
        ConsumerPorts {
            source: Arc::<ScriptedSource>::clone(&source),
            publisher: Arc::<RecordingPublisher>::clone(&publisher),
            processed: Arc::<MemoryLog>::clone(&log),
            heartbeat: Arc::<CountingBeat>::clone(&beat),
            handlers: Arc::new(
                HandlerRegistry::new()
                    .register(TYPE, Arc::<ScriptedHandler>::clone(&handler))
                    .unwrap(),
            ),
            metrics: Arc::<RecordedMetrics>::clone(&metrics),
            clock: Arc::new(clock),
        },
        ConsumerSettings {
            policy: RetryPolicy {
                max_attempts: 3,
                delay: Duration::from_secs(12),
            },
            poll_wait: Duration::from_secs(1),
        },
    );
    Fixture {
        source,
        publisher,
        log,
        beat,
        handler,
        metrics,
        consumer,
    }
}

fn delivery(headers: &[(&str, &str)]) -> IncomingRecord {
    record(envelope(EVENT_ID, TYPE), headers)
}

/// A record that came back through the retry topic.
fn retried(headers: &[(&str, &str)]) -> IncomingRecord {
    IncomingRecord {
        topic: "service.events.v1.retry".to_owned(),
        ..delivery(headers)
    }
}

/// `record` as written `ago` before the time of the clock of the fixture.
fn published(record: IncomingRecord, ago: u64) -> IncomingRecord {
    IncomingRecord {
        published_at: std::time::UNIX_EPOCH
            .checked_add(Duration::from_secs(NOW.saturating_sub(ago))),
        ..record
    }
}

fn key(event_type: &str) -> MessageKey {
    MessageKey {
        event_id: Uuid::parse(EVENT_ID).unwrap(),
        event_type: event_type.to_owned(),
    }
}

fn published_header(fixture: &Fixture, index: usize, name: &str) -> Option<String> {
    let published = fixture.publisher.published.lock().unwrap();
    published
        .get(index)?
        .headers
        .iter()
        .find(|(header, _)| header == name)
        .map(|(_, value)| String::from_utf8_lossy(value).into_owned())
}

#[tokio::test(start_paused = true)]
async fn a_message_delivered_twice_has_its_side_effect_once() {
    let twice = vec![Ok(vec![delivery(&[]), delivery(&[])])];
    let fixture = fixture(twice, ScriptedHandler::default());
    let before = Instant::now();

    let handled = fixture.consumer.run_once().await.unwrap();

    assert_eq!(handled, 2);
    assert_eq!(before.elapsed(), Duration::ZERO);
    assert_eq!(fixture.handler.calls(), 1);
    assert_eq!(fixture.log.status(&key(TYPE)), Some("done"));
    assert!(fixture.publisher.published.lock().unwrap().is_empty());
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 1);
    assert_eq!(fixture.source.commits.lock().unwrap()[0].len(), 2);
}

#[tokio::test(start_paused = true)]
async fn two_types_with_one_event_id_are_both_applied() {
    let other = record(envelope(EVENT_ID, "thing.confirmed"), &[]);
    let fixture = fixture(
        vec![Ok(vec![delivery(&[]), other])],
        ScriptedHandler::default(),
    );
    let second = Arc::new(ScriptedHandler::default());
    let consumer = MessageConsumer::new(
        ConsumerPorts {
            handlers: Arc::new(
                HandlerRegistry::new()
                    .register(TYPE, Arc::<ScriptedHandler>::clone(&fixture.handler))
                    .and_then(|registry| {
                        registry.register("thing.confirmed", Arc::<ScriptedHandler>::clone(&second))
                    })
                    .unwrap(),
            ),
            ..fixture.consumer.ports.clone()
        },
        fixture.consumer.settings,
    );

    consumer.run_once().await.unwrap();

    assert_eq!(fixture.handler.calls(), 1);
    assert_eq!(second.calls(), 1);
    assert_eq!(fixture.log.status(&key(TYPE)), Some("done"));
    assert_eq!(fixture.log.status(&key("thing.confirmed")), Some("done"));
}

#[tokio::test(start_paused = true)]
async fn a_transient_failure_goes_to_the_retry_topic_and_frees_the_message() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient("down".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], failing);

    fixture.consumer.run_once().await.unwrap();

    let published = fixture.publisher.published.lock().unwrap();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].topic, "service.events.v1.retry");
    drop(published);
    assert_eq!(
        published_header(&fixture, 0, "x-attempts").as_deref(),
        Some("1")
    );
    assert_eq!(fixture.log.status(&key(TYPE)), None);
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_retried_message_waits_beats_and_is_applied() {
    let returned = retried(&[
        ("x-attempts", "1"),
        ("x-original-topic", "service.events.v1"),
    ]);
    let fixture = fixture(vec![Ok(vec![returned])], ScriptedHandler::default());
    let before = Instant::now();

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(before.elapsed(), Duration::from_secs(12));
    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), 1 + 1 + 3);
    assert_eq!(fixture.handler.calls(), 1);
    assert_eq!(fixture.log.status(&key(TYPE)), Some("done"));
}

#[tokio::test(start_paused = true)]
async fn a_message_that_exhausts_its_attempts_is_parked_with_its_error() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient(
        "smtp refused ana@example.com".to_owned(),
    ))]);
    let last = retried(&[
        ("x-attempts", "2"),
        ("x-event-id", EVENT_ID),
        ("x-event-type", TYPE),
    ]);
    let fixture = fixture(vec![Ok(vec![last])], failing);

    fixture.consumer.run_once().await.unwrap();

    let topic = fixture.publisher.published.lock().unwrap()[0].topic.clone();
    assert_eq!(topic, "service.events.v1.dlq");
    assert_eq!(
        published_header(&fixture, 0, "x-error-class").as_deref(),
        Some("transient")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-error-message").as_deref(),
        Some("smtp refused [redacted]")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-attempts").as_deref(),
        Some("3")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-event-id").as_deref(),
        Some(EVENT_ID)
    );
    assert_eq!(
        published_header(&fixture, 0, "x-event-type").as_deref(),
        Some(TYPE)
    );
}

#[tokio::test(start_paused = true)]
async fn a_permanent_failure_is_parked_without_a_retry() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Permanent("bad".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], failing);

    let (recorder, _guard) = LogRecorder::install();
    fixture.consumer.run_once().await.unwrap();
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, "message parked as a dead letter");
    assert_eq!(lines[0].field("topic"), Some("service.events.v1.dlq"));
    assert_eq!(lines[0].field("class"), Some("permanent"));
    assert_eq!(lines[0].field("attempts"), Some("1"));

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
    assert_eq!(
        published_header(&fixture, 0, "x-error-class").as_deref(),
        Some("permanent")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-attempts").as_deref(),
        Some("1")
    );
}

#[tokio::test(start_paused = true)]
async fn a_record_that_is_no_envelope_is_parked_as_invalid() {
    let fixture = fixture(
        vec![Ok(vec![record(b"{".to_vec(), &[])])],
        ScriptedHandler::default(),
    );

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
    assert_eq!(
        published_header(&fixture, 0, "x-error-class").as_deref(),
        Some("invalid")
    );
    assert_eq!(fixture.handler.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_message_of_an_unknown_type_is_skipped_and_committed() {
    let unknown = record(envelope(EVENT_ID, "thing.deleted"), &[]);
    let fixture = fixture(vec![Ok(vec![unknown])], ScriptedHandler::default());
    let (recorder, _guard) = LogRecorder::install();

    fixture.consumer.run_once().await.unwrap();

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::DEBUG);
    assert_eq!(
        lines[0].message,
        "no handler for the event type; message skipped"
    );
    assert_eq!(lines[0].field("event_type"), Some("thing.deleted"));

    assert_eq!(fixture.handler.calls(), 0);
    assert!(fixture.publisher.published.lock().unwrap().is_empty());
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_message_held_by_another_worker_goes_to_the_retry_topic() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    fixture.log.put(&key(TYPE), "processing");

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(fixture.handler.calls(), 0);
    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.retry"
    );
    assert_eq!(fixture.log.status(&key(TYPE)), Some("processing"));
}

#[tokio::test(start_paused = true)]
async fn a_failed_poll_is_survived_after_a_rest() {
    let fixture = fixture(
        vec![Err(MessagingError::Unavailable)],
        ScriptedHandler::default(),
    );
    let before = Instant::now();
    let (recorder, _guard) = LogRecorder::install();

    let handled = fixture.consumer.run_once().await.unwrap();

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(lines[0].message, "the consumer could not poll");
    assert_eq!(
        lines[0].field("error"),
        Some("the message broker is unavailable")
    );
    assert_eq!(handled, 0);
    assert_eq!(before.elapsed(), Duration::from_secs(1));
    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), 0);
    assert!(fixture.source.commits.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_empty_poll_commits_nothing_and_beats() {
    let fixture = fixture(Vec::new(), ScriptedHandler::default());

    assert_eq!(fixture.consumer.run_once().await.unwrap(), 0);

    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), 1);
    assert!(fixture.source.commits.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_commit_ends_the_round_with_the_broker_error() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    *fixture.source.fail_commit.lock().unwrap() = true;

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(
        outcome,
        Err(ConsumerError::Broker(MessagingError::Unavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_retry_publication_ends_the_round_without_a_commit() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient("x".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], failing);
    *fixture.publisher.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(
        outcome,
        Err(ConsumerError::Broker(MessagingError::Unavailable))
    );
    assert!(fixture.source.commits.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_log_ends_the_round_without_a_commit() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    *fixture.log.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(outcome, Err(ConsumerError::Log(ProcessedStoreError)));
    assert!(fixture.source.commits.lock().unwrap().is_empty());
}

#[test]
fn the_errors_of_the_loop_tell_their_source() {
    assert_eq!(
        ConsumerError::Broker(MessagingError::Rejected).to_string(),
        "the message broker failed: the message broker refused the record"
    );
    assert_eq!(
        ConsumerError::Log(ProcessedStoreError).to_string(),
        "the log of the processed messages failed"
    );
}

#[tokio::test(start_paused = true)]
async fn the_loop_applies_what_arrives_and_ends_when_told_to_stop() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    let (stop, stopped) = oneshot::channel::<()>();
    let handler = Arc::clone(&fixture.handler);

    let both = async {
        tokio::join!(
            fixture.consumer.run(async {
                drop(stopped.await);
            }),
            async {
                while handler.calls() == 0 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                stop.send(()).unwrap();
            }
        )
    };
    // A loop that ends before the first round never applies the message: the time bound makes
    // that a failure instead of a wait without end.
    let (outcome, ()) = tokio::time::timeout(Duration::from_secs(60), both)
        .await
        .expect("the loop must keep running until it is told to stop");

    assert_eq!(outcome, Ok(()));
    assert_eq!(fixture.handler.calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_stop_during_the_delay_of_a_retry_commits_what_was_handled_and_ends() {
    let returned = IncomingRecord {
        payload: envelope(EVENT_ID, "thing.deleted"),
        ..retried(&[("x-attempts", "1")])
    };
    let fixture = fixture(
        vec![Ok(vec![delivery(&[]), returned])],
        ScriptedHandler::default(),
    );
    let before = Instant::now();

    let outcome = fixture
        .consumer
        .run(tokio::time::sleep(Duration::from_secs(1)))
        .await;

    assert_eq!(outcome, Ok(()));
    assert_eq!(before.elapsed(), Duration::from_secs(1));
    assert_eq!(fixture.handler.calls(), 1);
    let commits = fixture.source.commits.lock().unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_loop_returns_the_error_of_a_failed_round() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    *fixture.log.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run(std::future::pending()).await;

    assert_eq!(outcome, Err(ConsumerError::Log(ProcessedStoreError)));
}

#[tokio::test(start_paused = true)]
async fn handled_messages_are_counted_by_topic_and_stamp_the_clock() {
    let returned = retried(&[]);
    let unknown = record(envelope(EVENT_ID, "thing.deleted"), &[]);
    let fixture = fixture(
        vec![Ok(vec![delivery(&[]), unknown, returned])],
        ScriptedHandler::default(),
    );

    fixture.consumer.run_once().await.unwrap();

    let consumed = Counter::ConsumerMessagesConsumed;
    assert_eq!(
        fixture
            .metrics
            .count(consumed, Label::Topic, "service.events.v1"),
        3
    );
    assert_eq!(
        fixture
            .metrics
            .gauge(Gauge::ConsumerLastProcessedTimestampSeconds),
        Some(1_000.0)
    );
    assert_eq!(
        fixture
            .metrics
            .gauge(Gauge::ConsumerLastPollTimestampSeconds),
        Some(1_000.0)
    );
}

#[tokio::test(start_paused = true)]
async fn failed_messages_are_counted_by_topic_and_do_not_stamp_the_processing_time() {
    let invalid = record(b"not an envelope".to_vec(), &[]);
    let held = delivery(&[]);
    let fixture = fixture(vec![Ok(vec![invalid, held])], ScriptedHandler::default());
    fixture.log.put(&key(TYPE), "processing");

    fixture.consumer.run_once().await.unwrap();

    let failed = Counter::ConsumerMessagesFailed;
    assert_eq!(
        fixture
            .metrics
            .count(failed, Label::Topic, "service.events.v1"),
        2
    );
    assert_eq!(
        fixture.metrics.count(
            Counter::ConsumerMessagesConsumed,
            Label::Topic,
            "service.events.v1"
        ),
        0
    );
    assert_eq!(
        fixture
            .metrics
            .gauge(Gauge::ConsumerLastProcessedTimestampSeconds),
        None
    );
}

#[tokio::test(start_paused = true)]
async fn only_a_successful_poll_stamps_the_poll_time() {
    let failing = fixture(
        vec![Err(MessagingError::Unavailable)],
        ScriptedHandler::default(),
    );
    failing.consumer.run_once().await.unwrap();
    let empty = fixture(vec![Ok(vec![])], ScriptedHandler::default());
    empty.consumer.run_once().await.unwrap();

    assert_eq!(
        failing
            .metrics
            .gauge(Gauge::ConsumerLastPollTimestampSeconds),
        None
    );
    assert_eq!(
        empty.metrics.gauge(Gauge::ConsumerLastPollTimestampSeconds),
        Some(1_000.0)
    );
    assert_eq!(
        empty
            .metrics
            .gauge(Gauge::ConsumerLastProcessedTimestampSeconds),
        None
    );
}

#[test]
fn the_recorded_metrics_accept_every_kind_of_measurement() {
    let metrics = RecordedMetrics::default();

    metrics.set(Gauge::OutboxPending, 1.0);
    metrics.add(Gauge::HttpActiveRequests, &[], 1.0);
    metrics.observe(shared_domain::Histogram::HttpRequestDuration, &[], 1.0);

    assert_eq!(metrics.gauge(Gauge::OutboxPending), Some(1.0));
}

/// A dead letter the broker will never take must not stop the worker: it is committed past,
/// logged and counted.
#[tokio::test(start_paused = true)]
async fn a_dead_letter_the_broker_refuses_is_dropped_and_committed() {
    let invalid = record(b"not an envelope".to_vec(), &[]);
    let fixture = fixture(vec![Ok(vec![invalid])], ScriptedHandler::default());
    *fixture.publisher.refused.lock().unwrap() = vec![".dlq"];
    let (recorder, _guard) = LogRecorder::install();

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(outcome, Ok(1));
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 1);
    assert_eq!(
        fixture.metrics.count(
            Counter::ConsumerMessagesDropped,
            Label::Topic,
            "service.events.v1"
        ),
        1
    );
    assert!(recorder.lines().iter().any(|line| {
        line.level == tracing::Level::ERROR
            && line.message == "the broker refused the dead letter; the message is committed past"
            && line.field("topic") == Some("service.events.v1.dlq")
            && line.field("source") == Some("service.events.v1")
            && line.field("partition") == Some("0")
            && line.field("offset") == Some("1")
    }));
}

#[tokio::test(start_paused = true)]
async fn a_retry_the_broker_refuses_is_parked() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient("x".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], failing);
    *fixture.publisher.refused.lock().unwrap() = vec![".retry"];

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(outcome, Ok(1));
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 1);
    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
}

/// The dead-letter topic would refuse it whole, so only its place and identity go there.
#[tokio::test(start_paused = true)]
async fn a_record_above_the_size_limit_is_parked_without_its_payload() {
    let oversized = record(
        vec![b'x'; RECORD_MAX_BYTES + 1],
        &[("x-event-id", EVENT_ID), ("x-foreign", "kept elsewhere")],
    );
    let key = oversized.key.clone();
    assert!(key.is_some());
    let fixture = fixture(vec![Ok(vec![oversized])], ScriptedHandler::default());

    fixture.consumer.run_once().await.unwrap();

    let parked = fixture.publisher.published.lock().unwrap()[0].clone();
    assert_eq!(parked.payload, Vec::<u8>::new());
    assert_eq!(parked.key, key);
    assert_eq!(
        published_header(&fixture, 0, "x-payload-omitted").as_deref(),
        Some("65537")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-source-offset").as_deref(),
        Some("1")
    );
    assert_eq!(
        published_header(&fixture, 0, "x-event-id").as_deref(),
        Some(EVENT_ID)
    );
    assert_eq!(published_header(&fixture, 0, "x-foreign"), None);
}

/// A transient failure of an oversized record cannot be retried: its copy could be refused.
#[tokio::test(start_paused = true)]
async fn a_failed_record_above_the_size_limit_goes_to_the_dead_letters_at_once() {
    let padding = "x".repeat(RECORD_MAX_BYTES);
    let big = record(
        format!(r#"{{"id":"{EVENT_ID}","type":"{TYPE}","data":"{padding}"}}"#).into_bytes(),
        &[],
    );
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient("x".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![big])], failing);

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
}

/// What is left of the delay since the record was written, not the whole delay again.
#[tokio::test(start_paused = true)]
async fn a_retry_waits_only_what_is_left_of_its_delay() {
    let fixture = fixture(
        vec![Ok(vec![published(retried(&[]), 8)])],
        ScriptedHandler::default(),
    );
    let before = Instant::now();

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(before.elapsed(), Duration::from_secs(4));
}

/// The waits of one batch stay below one delay, however its records are dated, so that the next
/// poll is never too late for the group.
#[tokio::test(start_paused = true)]
async fn the_waits_of_one_batch_stay_within_one_delay() {
    let batch = vec![retried(&[]), retried(&[]), retried(&[])];
    let fixture = fixture(vec![Ok(batch)], ScriptedHandler::default());
    let before = Instant::now();

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(before.elapsed(), Duration::from_secs(12));
}

#[tokio::test(start_paused = true)]
async fn each_waited_record_is_committed_at_once() {
    let batch = vec![published(retried(&[]), 8), delivery(&[])];
    let fixture = fixture(vec![Ok(batch)], ScriptedHandler::default());

    fixture.consumer.run_once().await.unwrap();

    let commits = fixture.source.commits.lock().unwrap();
    assert_eq!(commits.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
}

#[tokio::test(start_paused = true)]
async fn an_applied_message_is_not_waited_for() {
    let fixture = fixture(vec![Ok(vec![retried(&[])])], ScriptedHandler::default());
    fixture.log.put(&key(TYPE), "done");
    let before = Instant::now();

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(before.elapsed(), Duration::ZERO);
}

/// Nobody failed at it: the worker that held it may have crashed, and its lease outlives the
/// attempts.
#[tokio::test(start_paused = true)]
async fn a_message_that_another_worker_holds_uses_no_attempt() {
    let held = retried(&[("x-attempts", "2")]);
    let fixture = fixture(vec![Ok(vec![held])], ScriptedHandler::default());
    fixture.log.put(&key(TYPE), "processing");

    fixture.consumer.run_once().await.unwrap();

    let published = fixture.publisher.published.lock().unwrap()[0].topic.clone();
    assert_eq!(published, "service.events.v1.retry");
    assert_eq!(
        published_header(&fixture, 0, "x-attempts").as_deref(),
        Some("2")
    );
}

#[tokio::test(start_paused = true)]
async fn a_stop_between_two_records_ends_the_batch() {
    let fixture = fixture(vec![], ScriptedHandler::default());
    let records = vec![delivery(&[]), delivery(&[])];
    let mut asked = 0_u32;
    let stop = std::pin::pin!(std::future::poll_fn(move |_| {
        asked += 1;
        if asked == 1 {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    }));

    let stopped = fixture.consumer.handle_batch(&records, stop).await.unwrap();

    assert!(stopped);
    assert_eq!(fixture.source.commits.lock().unwrap()[0].len(), 1);
    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), 2);
}

/// A member that only disappears keeps its partitions until its session times out.
#[tokio::test(start_paused = true)]
async fn the_loop_leaves_the_group_when_it_is_stopped() {
    // Each failed poll rests a second: the stop comes in the second round.
    let down = vec![
        Err(MessagingError::Unavailable),
        Err(MessagingError::Unavailable),
    ];
    let fixture = fixture(down, ScriptedHandler::default());

    fixture
        .consumer
        .run(tokio::time::sleep(Duration::from_millis(1_500)))
        .await
        .unwrap();

    assert_eq!(fixture.source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn the_loop_leaves_the_group_after_a_failed_round() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    *fixture.log.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run(std::future::pending()).await;

    assert!(outcome.is_err());
    assert_eq!(fixture.source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_record_of_the_retry_topic_that_is_no_envelope_is_parked_after_its_delay() {
    let invalid = IncomingRecord {
        payload: b"not an envelope".to_vec(),
        ..retried(&[])
    };
    let fixture = fixture(vec![Ok(vec![invalid])], ScriptedHandler::default());

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
}

/// Every poll fails on a batch that cannot be read, by design: a restart would not help and would
/// stall the other partitions too.
#[rstest::rstest]
#[case::unreadable_batch(MessagingError::Unreadable, 1)]
#[case::unreachable_broker(MessagingError::Unavailable, 0)]
#[tokio::test(start_paused = true)]
async fn only_an_unreadable_batch_keeps_the_worker_alive(
    #[case] failure: MessagingError,
    #[case] beats: usize,
) {
    let fixture = fixture(vec![Err(failure)], ScriptedHandler::default());

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), beats);
    assert_eq!(
        fixture
            .metrics
            .gauge(Gauge::ConsumerLastPollTimestampSeconds),
        None
    );
}

/// The retry topic cannot take it, so the message another worker holds is parked.
#[tokio::test(start_paused = true)]
async fn a_held_message_that_cannot_be_put_back_is_parked() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    fixture.log.put(&key(TYPE), "processing");
    *fixture.publisher.refused.lock().unwrap() = vec![".retry"];

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "service.events.v1.dlq"
    );
}

#[rstest::rstest]
#[case::whole(b"not an envelope".to_vec())]
#[case::without_its_value(vec![b'x'; RECORD_MAX_BYTES + 1])]
#[tokio::test(start_paused = true)]
async fn a_dead_letter_that_cannot_be_published_ends_the_round(#[case] payload: Vec<u8>) {
    let fixture = fixture(
        vec![Ok(vec![record(payload, &[])])],
        ScriptedHandler::default(),
    );
    *fixture.publisher.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run_once().await;

    assert_eq!(
        outcome,
        Err(ConsumerError::Broker(MessagingError::Unavailable))
    );
    assert_eq!(fixture.source.commits.lock().unwrap().len(), 0);
}
