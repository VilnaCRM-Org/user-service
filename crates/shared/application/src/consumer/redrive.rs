//! `service redrive`: lists the messages of a dead-letter topic and puts them back on their topic.

use std::time::Duration;

use shared_domain::port::consumption::{DeadLetterSource, IncomingRecord};
use shared_domain::port::messaging::{
    HEADER_EVENT_ID, HEADER_EVENT_TYPE, MessagePublisher, MessagingError,
};

use super::dead_letter::{
    HEADER_ATTEMPTS, HEADER_ERROR_CLASS, HEADER_PAYLOAD_OMITTED, HEADER_SOURCE_OFFSET,
    HEADER_SOURCE_PARTITION, HEADER_SOURCE_TOPIC, redriven_record,
};

/// How long one poll of the dead-letter topic waits: a topic with nothing left ends the redrive.
const POLL_WAIT: Duration = Duration::from_secs(2);

/// How many polls in a row may find nothing before the topic counts as drained: the first poll of a
/// new group member can end while it still joins the group.
const EMPTY_POLLS: usize = 3;

/// What to redrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedriveRequest {
    /// The most messages to take.
    pub limit: usize,
    /// List the messages without republishing or committing them.
    pub dry_run: bool,
    /// Publish from the oldest record when the group holds no committed offset.
    pub from_oldest: bool,
}

/// The longest header value of an entry, in characters.
const SHOWN_LIMIT: usize = 100;

/// A dead letter, as the operator sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedriveEntry {
    /// The dead-letter topic it was read from.
    pub topic: String,
    /// Partition and offset in that topic.
    pub position: (i32, i64),
    /// The header `x-event-id`.
    pub event_id: Option<String>,
    /// The header `x-event-type`.
    pub event_type: Option<String>,
    /// The header `x-error-class`.
    pub error_class: Option<String>,
    /// The header `x-attempts`.
    pub attempts: Option<String>,
    /// Set when the dead letter was parked without its value, which a redrive cannot republish.
    pub omitted: Option<Omitted>,
}

/// Where the value of a dead letter that was parked without it is, as its headers say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Omitted {
    /// The header `x-payload-omitted`: the size of the value in bytes.
    pub bytes: String,
    /// The headers `x-source-topic`, `x-source-partition` and `x-source-offset`, `-` when missing.
    pub source: (String, String, String),
}

impl RedriveEntry {
    fn of(record: &IncomingRecord) -> Self {
        let text = |name: &str| record.header_text(name).map(shown);
        Self {
            topic: record.topic.clone(),
            position: (record.partition, record.offset),
            event_id: text(HEADER_EVENT_ID),
            event_type: text(HEADER_EVENT_TYPE),
            error_class: text(HEADER_ERROR_CLASS),
            attempts: text(HEADER_ATTEMPTS),
            omitted: text(HEADER_PAYLOAD_OMITTED).map(|bytes| {
                let at = |name: &str| text(name).unwrap_or_else(|| "-".to_owned());
                Omitted {
                    bytes,
                    source: (
                        at(HEADER_SOURCE_TOPIC),
                        at(HEADER_SOURCE_PARTITION),
                        at(HEADER_SOURCE_OFFSET),
                    ),
                }
            }),
        }
    }
}

/// Format characters that reorder or hide the text around them on a terminal.
const fn reorders_or_hides(character: char) -> bool {
    matches!(
        character,
        '\u{00ad}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// A header value as it may reach a terminal: any producer wrote it, so it keeps no control
/// character and at most [`SHOWN_LIMIT`] characters.
fn shown(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control() && !reorders_or_hides(*character))
        .take(SHOWN_LIMIT)
        .collect()
}

/// What a redrive found and did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RedriveReport {
    /// The dead letters taken, in the order they were read.
    pub entries: Vec<RedriveEntry>,
    /// How many of them were republished: zero for a dry run.
    pub republished: usize,
    /// The group holds no committed offset, so the read started at the oldest record.
    pub never_committed: bool,
    /// Dead letters without a value that were committed past.
    pub skipped: usize,
}

/// Why a redrive stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RedriveError {
    /// The broker failed. The messages already republished are committed first.
    #[error("the redrive stopped after {republished} message(s): {cause}")]
    Broker {
        /// Messages republished before the failure.
        republished: usize,
        /// The failure.
        cause: MessagingError,
    },
    /// A first read of the topic, or a group whose offsets the broker dropped.
    #[error(
        "nothing was republished: the redrive group holds no committed offset although the \
         dead-letter topic has records, so this run would start at the oldest one and could publish \
         records that were redriven before (the broker drops the offsets of an idle group after \
         offsets.retention.minutes). List them with --dry-run, then pass --from-oldest"
    )]
    NoCommit,
    /// Another member holds the partitions.
    #[error(
        "nothing was read: the redrive got no partition of the dead-letter topic. Another redrive \
         may be running, or one that was killed still holds it; try again in a minute"
    )]
    NotAssigned,
}

/// Takes up to `request.limit` messages from `source` and, unless it is a dry run, republishes them
/// to their original topic and commits them. The source leaves its group on every way out.
///
/// # Errors
///
/// [`RedriveError`] when the broker failed (what was republished before is committed), when the
/// group committed nothing yet and `request.from_oldest` is not set, and when the source got no
/// partition.
pub async fn redrive(
    source: &dyn DeadLetterSource,
    publisher: &dyn MessagePublisher,
    request: RedriveRequest,
) -> Result<RedriveReport, RedriveError> {
    let outcome = run(source, publisher, request).await;
    source.close().await;
    outcome
}

/// The redrive itself, without leaving the group.
async fn run(
    source: &dyn DeadLetterSource,
    publisher: &dyn MessagePublisher,
    request: RedriveRequest,
) -> Result<RedriveReport, RedriveError> {
    let never_committed = source
        .never_committed()
        .await
        .map_err(|cause| RedriveError::Broker {
            republished: 0,
            cause,
        })?;
    if never_committed && !request.dry_run && !request.from_oldest {
        return Err(RedriveError::NoCommit);
    }
    let mut report = RedriveReport {
        never_committed,
        ..RedriveReport::default()
    };
    let ends = source
        .end_offsets()
        .await
        .map_err(|cause| RedriveError::Broker {
            republished: 0,
            cause,
        })?;
    let outcome = take(source, publisher, (request, &ends), &mut report).await;
    let republished = report.republished;
    outcome.map_err(|cause| RedriveError::Broker { republished, cause })?;
    if report.entries.is_empty() && !source.assigned().await {
        return Err(RedriveError::NotAssigned);
    }
    Ok(report)
}

/// Reads and republishes until the limit is reached or the topic has nothing more that it held at
/// the start: a record that a running consumer parks again meanwhile is left for the next run,
/// or a bad one would go round until the limit. Each batch is committed once the broker confirmed
/// its publishes, so a run that is stopped later does not publish it again.
async fn take(
    source: &dyn DeadLetterSource,
    publisher: &dyn MessagePublisher,
    (request, ends): (RedriveRequest, &[(i32, i64)]),
    report: &mut RedriveReport,
) -> Result<(), MessagingError> {
    let mut empty_polls = 0_usize;
    while report.entries.len() < request.limit && empty_polls < EMPTY_POLLS {
        let mut records = source.poll(POLL_WAIT).await?;
        records.retain(|record| was_there(record, ends));
        if records.is_empty() {
            empty_polls = empty_polls.saturating_add(1);
            continue;
        }
        empty_polls = 0;
        records.truncate(request.limit.saturating_sub(report.entries.len()));
        report.entries.extend(records.iter().map(RedriveEntry::of));
        if !request.dry_run {
            republish(source, publisher, &records, report).await?;
        }
    }
    Ok(())
}

/// Whether the record was in the topic when the redrive started.
fn was_there(record: &IncomingRecord, ends: &[(i32, i64)]) -> bool {
    ends.iter()
        .any(|(partition, end)| *partition == record.partition && record.offset < *end)
}

/// Records where the value of a skipped dead letter is, also when the run fails later and prints
/// no report.
fn log_skipped(omitted: &Omitted) {
    let (source, partition, offset) = &omitted.source;
    let bytes = &omitted.bytes;
    let message = "a dead letter without its value is committed past";
    tracing::warn!(source, partition, offset, bytes, "{message}");
}

/// Republishes `records` and commits those that the broker confirmed, also when a later one fails.
/// A dead letter without its value has nothing to republish: it is committed past.
async fn republish(
    source: &dyn DeadLetterSource,
    publisher: &dyn MessagePublisher,
    records: &[IncomingRecord],
    report: &mut RedriveReport,
) -> Result<(), MessagingError> {
    let mut confirmed = 0_usize;
    let mut sent = 0_usize;
    let mut outcome = Ok(());
    for record in records {
        if let Some(omitted) = RedriveEntry::of(record).omitted {
            log_skipped(&omitted);
        } else {
            outcome = publisher.publish(redriven_record(record)).await;
            if outcome.is_err() {
                break;
            }
            sent = sent.saturating_add(1);
        }
        confirmed = confirmed.saturating_add(1);
    }
    report.republished = report.republished.saturating_add(sent);
    report.skipped = report
        .skipped
        .saturating_add(confirmed.saturating_sub(sent));
    if let Some(done) = records.get(..confirmed).filter(|done| !done.is_empty()) {
        source.commit(done).await?;
    }
    outcome
}

#[cfg(test)]
mod tests;
