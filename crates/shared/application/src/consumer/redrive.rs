//! `service redrive`: lists the messages of a dead-letter topic and puts them back on their topic.

use std::time::Duration;

use shared_domain::port::consumption::{IncomingRecord, MessageSource};
use shared_domain::port::messaging::{
    HEADER_EVENT_ID, HEADER_EVENT_TYPE, MessagePublisher, MessagingError,
};

use super::dead_letter::{HEADER_ATTEMPTS, HEADER_ERROR_CLASS, redriven_record};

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
}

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
}

impl RedriveEntry {
    fn of(record: &IncomingRecord) -> Self {
        let text = |name: &str| record.header_text(name).map(str::to_owned);
        Self {
            topic: record.topic.clone(),
            position: (record.partition, record.offset),
            event_id: text(HEADER_EVENT_ID),
            event_type: text(HEADER_EVENT_TYPE),
            error_class: text(HEADER_ERROR_CLASS),
            attempts: text(HEADER_ATTEMPTS),
        }
    }
}

/// What a redrive found and did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RedriveReport {
    /// The dead letters taken, in the order they were read.
    pub entries: Vec<RedriveEntry>,
    /// How many of them were republished: zero for a dry run.
    pub republished: usize,
}

/// Why a redrive stopped. The messages already republished are committed first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the redrive stopped after {republished} message(s): {cause}")]
pub struct RedriveError {
    /// Messages republished before the failure.
    pub republished: usize,
    /// The failure.
    pub cause: MessagingError,
}

/// Takes up to `request.limit` messages from `source` and, unless it is a dry run, republishes them
/// to their original topic and commits them.
///
/// # Errors
///
/// [`RedriveError`] when the broker failed; what was republished before is committed.
pub async fn redrive(
    source: &dyn MessageSource,
    publisher: &dyn MessagePublisher,
    request: RedriveRequest,
) -> Result<RedriveReport, RedriveError> {
    let mut report = RedriveReport::default();
    let mut taken: Vec<IncomingRecord> = Vec::new();
    let outcome = take(source, publisher, request, &mut report, &mut taken).await;
    if !request.dry_run && !taken.is_empty() {
        source.commit(&taken).await.map_err(|cause| RedriveError {
            republished: report.republished,
            cause,
        })?;
    }
    let republished = report.republished;
    match outcome {
        Ok(()) => Ok(report),
        Err(cause) => Err(RedriveError { republished, cause }),
    }
}

/// Reads and republishes until the limit is reached or the topic has nothing more.
async fn take(
    source: &dyn MessageSource,
    publisher: &dyn MessagePublisher,
    request: RedriveRequest,
    report: &mut RedriveReport,
    taken: &mut Vec<IncomingRecord>,
) -> Result<(), MessagingError> {
    let mut empty_polls = 0_usize;
    while report.entries.len() < request.limit && empty_polls < EMPTY_POLLS {
        let records = source.poll(POLL_WAIT).await?;
        if records.is_empty() {
            empty_polls = empty_polls.saturating_add(1);
            continue;
        }
        empty_polls = 0;
        let room = request.limit.saturating_sub(report.entries.len());
        for record in records.into_iter().take(room) {
            report.entries.push(RedriveEntry::of(&record));
            if !request.dry_run {
                publisher.publish(redriven_record(&record)).await?;
                report.republished = report.republished.saturating_add(1);
                taken.push(record);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
