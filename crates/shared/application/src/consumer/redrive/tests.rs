use std::sync::atomic::Ordering;

use test_support::log::LogRecorder;

use super::*;
use crate::consumer::fakes::{EVENT_ID, RecordingPublisher, ScriptedSource, envelope, record};

fn dead_letter(offset: i64) -> IncomingRecord {
    let mut parked = record(
        envelope(EVENT_ID, "thing.created"),
        &[
            ("x-event-id", EVENT_ID),
            ("x-event-type", "thing.created"),
            ("x-attempts", "3"),
            ("x-error-class", "transient"),
            ("x-error-message", "down"),
            ("x-original-topic", "user.events.v1"),
        ],
    );
    parked.topic = "user.events.v1.dlq".to_owned();
    parked.offset = offset;
    parked
}

#[tokio::test]
async fn a_dry_run_lists_the_messages_and_changes_nothing() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(4), dead_letter(5)])]);
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 10,
            dry_run: true,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.republished, 0);
    assert_eq!(
        report.entries,
        vec![
            RedriveEntry {
                topic: "user.events.v1.dlq".to_owned(),
                position: (0, 4),
                event_id: Some(EVENT_ID.to_owned()),
                event_type: Some("thing.created".to_owned()),
                error_class: Some("transient".to_owned()),
                attempts: Some("3".to_owned()),
                omitted: None,
            },
            RedriveEntry {
                position: (0, 5),
                ..report.entries[0].clone()
            },
        ]
    );
    assert!(publisher.published.lock().unwrap().is_empty());
    assert!(source.commits.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_redrive_republishes_with_the_same_identity_and_commits_what_it_took() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(4), dead_letter(5)])]);
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 10,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.republished, 2);
    let sent = publisher.published.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].topic, "user.events.v1");
    assert_eq!(
        sent[0].headers,
        vec![
            ("x-event-id".to_owned(), EVENT_ID.as_bytes().to_vec()),
            ("x-event-type".to_owned(), b"thing.created".to_vec()),
        ]
    );
    drop(sent);
    let commits = source.commits.lock().unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].len(), 2);
}

#[tokio::test]
async fn the_limit_caps_what_is_taken_and_committed() {
    let source = ScriptedSource::with(vec![Ok(vec![
        dead_letter(1),
        dead_letter(2),
        dead_letter(3),
    ])]);
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 2,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.republished, 2);
    assert_eq!(source.commits.lock().unwrap()[0].len(), 2);
    // The limit is reached by the first poll: no further poll is made.
    assert_eq!(source.poll_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn polling_goes_on_until_the_limit_and_stops_after_three_empty_polls() {
    let source = ScriptedSource::with(vec![
        Ok(Vec::new()),
        Ok(vec![dead_letter(1)]),
        Ok(vec![dead_letter(2)]),
    ]);
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 5,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.republished, 2);
    assert_eq!(source.poll_calls.load(Ordering::SeqCst), 6);
}

#[tokio::test]
async fn an_empty_topic_gives_an_empty_report_and_no_commit() {
    let source = ScriptedSource::default();
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 5,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report, RedriveReport::default());
    assert!(source.commits.lock().unwrap().is_empty());
    assert_eq!(source.poll_calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_failed_publication_stops_and_commits_what_went_back() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(1)])]);
    let publisher = RecordingPublisher::default();
    *publisher.fail.lock().unwrap() = true;

    let error = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 5,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap_err();

    assert_eq!(
        error,
        RedriveError::Broker {
            republished: 0,
            cause: MessagingError::Unavailable
        }
    );
    assert!(source.commits.lock().unwrap().is_empty());
    assert_eq!(
        error.to_string(),
        "the redrive stopped after 0 message(s): the message broker is unavailable"
    );
}

#[tokio::test]
async fn a_failed_poll_after_a_republication_still_commits_it() {
    let source = ScriptedSource::with(vec![
        Ok(vec![dead_letter(1)]),
        Err(MessagingError::Unavailable),
    ]);
    let publisher = RecordingPublisher::default();

    let error = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 5,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap_err();

    assert!(matches!(error, RedriveError::Broker { republished: 1, .. }));
    assert_eq!(source.commits.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_commit_is_reported() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(1)])]);
    *source.fail_commit.lock().unwrap() = true;
    let publisher = RecordingPublisher::default();

    let error = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 5,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap_err();

    assert_eq!(
        error,
        RedriveError::Broker {
            republished: 1,
            cause: MessagingError::Unavailable
        }
    );
}

/// A request for up to ten messages that does not allow a read from the oldest record.
fn request(dry_run: bool) -> RedriveRequest {
    RedriveRequest {
        limit: 10,
        dry_run,
        from_oldest: false,
    }
}

fn uncommitted() -> ScriptedSource {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(4)])]);
    *source.never_committed.lock().unwrap() = true;
    source
}

#[tokio::test]
async fn a_group_without_a_commit_publishes_nothing() {
    let source = uncommitted();
    let publisher = RecordingPublisher::default();

    let outcome = redrive(&source, &publisher, request(false)).await;

    assert_eq!(outcome, Err(RedriveError::NoCommit));
    assert!(publisher.published.lock().unwrap().is_empty());
    assert_eq!(source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_dry_run_and_the_flag_read_from_the_oldest_record() {
    for (dry_run, republished) in [(true, 0), (false, 1)] {
        let source = uncommitted();
        let publisher = RecordingPublisher::default();
        let asked = RedriveRequest {
            from_oldest: !dry_run,
            ..request(dry_run)
        };

        let report = redrive(&source, &publisher, asked).await.unwrap();

        assert_eq!(
            (report.republished, report.never_committed),
            (republished, true)
        );
        assert_eq!(source.closed.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn a_run_without_a_partition_is_no_empty_topic() {
    let source = ScriptedSource::default();
    *source.unassigned.lock().unwrap() = true;

    let outcome = redrive(&source, &RecordingPublisher::default(), request(true)).await;

    assert_eq!(outcome, Err(RedriveError::NotAssigned));
    assert_eq!(source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failed_poll_leaves_the_group_too() {
    let source = ScriptedSource::with(vec![Err(MessagingError::Unavailable)]);

    let outcome = redrive(&source, &RecordingPublisher::default(), request(false)).await;

    assert!(outcome.is_err());
    assert_eq!(source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn offsets_that_cannot_be_read_publish_nothing() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(4)])]);
    *source.fail_offsets.lock().unwrap() = true;
    let publisher = RecordingPublisher::default();

    let outcome = redrive(&source, &publisher, request(false)).await;

    assert_eq!(
        outcome,
        Err(RedriveError::Broker {
            republished: 0,
            cause: MessagingError::Unavailable
        })
    );
    assert!(publisher.published.lock().unwrap().is_empty());
    assert_eq!(source.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_batch_is_committed_before_the_next_poll() {
    let source = ScriptedSource::with(vec![
        Ok(vec![dead_letter(4), dead_letter(5)]),
        Ok(vec![dead_letter(6)]),
    ]);
    let publisher = RecordingPublisher::default();

    let report = redrive(&source, &publisher, request(false)).await.unwrap();

    assert_eq!(report.republished, 3);
    // A run that is stopped while it waits for more has committed all it published.
    assert_eq!(*source.commits_at_poll.lock().unwrap(), [0, 1, 2, 2, 2]);
    assert_eq!(source.commits.lock().unwrap().len(), 2);
}

/// A dead letter that lost its value cannot be applied; publishing it would only park it again.
#[tokio::test]
async fn a_dead_letter_without_its_payload_is_committed_and_not_republished() {
    let mut omitted = dead_letter(4);
    omitted
        .headers
        .push(("x-payload-omitted".to_owned(), b"70000".to_vec()));
    let source = ScriptedSource::with(vec![Ok(vec![omitted, dead_letter(5)])]);
    let publisher = RecordingPublisher::default();

    let (recorder, _guard) = LogRecorder::install();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 10,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.entries.len(), 2);
    assert_eq!((report.republished, report.skipped), (1, 1));
    assert_eq!(publisher.published.lock().unwrap().len(), 1);
    assert_eq!(source.commits.lock().unwrap()[0].len(), 2);
    assert!(recorder.lines().iter().any(|line| {
        line.message == "a dead letter without its value is committed past"
            && line.field("bytes") == Some("70000")
    }));
    let omitted = report.entries[0].omitted.clone().unwrap();
    assert_eq!(omitted.bytes, "70000");
    assert_eq!(
        omitted.source,
        ("-".to_owned(), "-".to_owned(), "-".to_owned())
    );
}

/// A consumer that runs beside the redrive parks a bad record again while the redrive reads on.
#[tokio::test]
async fn what_arrived_after_the_start_is_left_for_the_next_run() {
    let source = ScriptedSource::with(vec![
        Ok(vec![dead_letter(4)]),
        Ok(vec![dead_letter(5)]),
        Ok(vec![dead_letter(6)]),
    ]);
    *source.ends.lock().unwrap() = Some(vec![(0, 5)]);
    let publisher = RecordingPublisher::default();

    let report = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 100,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!((report.entries.len(), report.republished), (1, 1));
    assert_eq!(source.commits.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_redrive_that_cannot_read_the_end_of_the_topic_republishes_nothing() {
    let source = ScriptedSource::with(vec![Ok(vec![dead_letter(4)])]);
    *source.never_committed.lock().unwrap() = false;
    *source.fail_ends.lock().unwrap() = true;
    let publisher = RecordingPublisher::default();

    let outcome = redrive(
        &source,
        &publisher,
        RedriveRequest {
            limit: 100,
            dry_run: false,
            from_oldest: false,
        },
    )
    .await;

    assert_eq!(
        outcome,
        Err(RedriveError::Broker {
            republished: 0,
            cause: MessagingError::Unavailable
        })
    );
    assert_eq!(publisher.published.lock().unwrap().len(), 0);
}

/// Any producer writes these headers, and the operator reads them in a terminal.
#[tokio::test]
async fn header_values_are_shown_without_control_characters_and_cut() {
    let mut hostile = dead_letter(4);
    hostile.headers = vec![
        (
            "x-event-id".to_owned(),
            "a\x1b[2J\r\n\u{202e}b\x07".as_bytes().to_vec(),
        ),
        ("x-event-type".to_owned(), "t".repeat(500).into_bytes()),
    ];
    let source = ScriptedSource::with(vec![Ok(vec![hostile])]);

    let report = redrive(
        &source,
        &RecordingPublisher::default(),
        RedriveRequest {
            limit: 10,
            dry_run: true,
            from_oldest: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(report.entries[0].event_id.as_deref(), Some("a[2Jb"));
    assert_eq!(report.entries[0].event_type, Some("t".repeat(100)));
}
