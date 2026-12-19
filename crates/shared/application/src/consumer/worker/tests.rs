use std::sync::atomic::Ordering;

use shared_domain::port::consumption::MessageKey;
use shared_domain::value_object::uuid::Uuid;
use test_support::clock::FakeClock;
use test_support::log::LogRecorder;
use tokio::sync::oneshot;

use super::*;
use crate::consumer::fakes::{
    CountingBeat, EVENT_ID, MemoryLog, RecordedMetrics, RecordingPublisher, ScriptedHandler,
    ScriptedSource, envelope, record,
};

const TYPE: &str = "user.registered";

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
    let clock = FakeClock::at(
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
                HandlerRegistry::new().with(TYPE, Arc::<ScriptedHandler>::clone(&handler)),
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
    let before = tokio::time::Instant::now();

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
    let other = record(envelope(EVENT_ID, "user.confirmed"), &[]);
    let fixture = fixture(
        vec![Ok(vec![delivery(&[]), other])],
        ScriptedHandler::default(),
    );
    let second = Arc::new(ScriptedHandler::default());
    let consumer = MessageConsumer::new(
        ConsumerPorts {
            handlers: Arc::new(
                HandlerRegistry::new()
                    .with(TYPE, Arc::<ScriptedHandler>::clone(&fixture.handler))
                    .with("user.confirmed", Arc::<ScriptedHandler>::clone(&second)),
            ),
            ..fixture.consumer.ports.clone()
        },
        fixture.consumer.settings,
    );

    consumer.run_once().await.unwrap();

    assert_eq!(fixture.handler.calls(), 1);
    assert_eq!(second.calls(), 1);
    assert_eq!(fixture.log.status(&key(TYPE)), Some("done"));
    assert_eq!(fixture.log.status(&key("user.confirmed")), Some("done"));
}

#[tokio::test(start_paused = true)]
async fn a_transient_failure_goes_to_the_retry_topic_and_frees_the_message() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient("down".to_owned()))]);
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], failing);

    fixture.consumer.run_once().await.unwrap();

    let published = fixture.publisher.published.lock().unwrap();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].topic, "user.events.v1.retry");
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
    let retried = delivery(&[("x-attempts", "1"), ("x-original-topic", "user.events.v1")]);
    let fixture = fixture(vec![Ok(vec![retried])], ScriptedHandler::default());
    let before = tokio::time::Instant::now();

    fixture.consumer.run_once().await.unwrap();

    assert_eq!(before.elapsed(), Duration::from_secs(12));
    assert_eq!(fixture.beat.0.load(Ordering::SeqCst), 1 + 3);
    assert_eq!(fixture.handler.calls(), 1);
    assert_eq!(fixture.log.status(&key(TYPE)), Some("done"));
}

#[tokio::test(start_paused = true)]
async fn a_message_that_exhausts_its_attempts_is_parked_with_its_error() {
    let failing = ScriptedHandler::answering(vec![Err(HandlerError::Transient(
        "smtp refused ana@example.com".to_owned(),
    ))]);
    let last = delivery(&[
        ("x-attempts", "2"),
        ("x-event-id", EVENT_ID),
        ("x-event-type", TYPE),
    ]);
    let fixture = fixture(vec![Ok(vec![last])], failing);

    fixture.consumer.run_once().await.unwrap();

    let topic = fixture.publisher.published.lock().unwrap()[0].topic.clone();
    assert_eq!(topic, "user.events.v1.dlq");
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
    assert_eq!(lines[0].field("topic"), Some("user.events.v1.dlq"));
    assert_eq!(lines[0].field("class"), Some("permanent"));
    assert_eq!(lines[0].field("attempts"), Some("1"));

    assert_eq!(
        fixture.publisher.published.lock().unwrap()[0].topic,
        "user.events.v1.dlq"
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
        "user.events.v1.dlq"
    );
    assert_eq!(
        published_header(&fixture, 0, "x-error-class").as_deref(),
        Some("invalid")
    );
    assert_eq!(fixture.handler.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_message_of_an_unknown_type_is_skipped_and_committed() {
    let unknown = record(envelope(EVENT_ID, "user.deleted"), &[]);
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
    assert_eq!(lines[0].field("event_type"), Some("user.deleted"));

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
        "user.events.v1.retry"
    );
    assert_eq!(fixture.log.status(&key(TYPE)), Some("processing"));
}

#[tokio::test(start_paused = true)]
async fn a_failed_poll_is_survived_after_a_rest() {
    let fixture = fixture(
        vec![Err(MessagingError::Unavailable)],
        ScriptedHandler::default(),
    );
    let before = tokio::time::Instant::now();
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
async fn the_loop_returns_the_error_of_a_failed_round() {
    let fixture = fixture(vec![Ok(vec![delivery(&[])])], ScriptedHandler::default());
    *fixture.log.fail.lock().unwrap() = true;

    let outcome = fixture.consumer.run(std::future::pending()).await;

    assert_eq!(outcome, Err(ConsumerError::Log(ProcessedStoreError)));
}

#[tokio::test(start_paused = true)]
async fn handled_messages_are_counted_by_topic_and_stamp_the_clock() {
    let retried = IncomingRecord {
        topic: "user.events.v1.retry".to_owned(),
        ..delivery(&[])
    };
    let unknown = record(envelope(EVENT_ID, "user.deleted"), &[]);
    let fixture = fixture(
        vec![Ok(vec![delivery(&[]), unknown, retried])],
        ScriptedHandler::default(),
    );

    fixture.consumer.run_once().await.unwrap();

    let consumed = Counter::ConsumerMessagesConsumed;
    assert_eq!(
        fixture
            .metrics
            .count(consumed, Label::Topic, "user.events.v1"),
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
            .count(failed, Label::Topic, "user.events.v1"),
        2
    );
    assert_eq!(
        fixture.metrics.count(
            Counter::ConsumerMessagesConsumed,
            Label::Topic,
            "user.events.v1"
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
    test_support::exercise::metrics(&RecordedMetrics::default());
}
