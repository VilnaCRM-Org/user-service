//! `service redrive --topic --limit [--dry-run] [--from-oldest]`: lists the dead letters of a topic, or puts them
//! back on it.

use std::io::Write;
use std::process::ExitCode;

use shared_application::consumer::dead_letter::dead_letter_topic;
use shared_application::consumer::{Omitted, RedriveEntry, RedriveReport, RedriveRequest, redrive};
use shared_domain::BoxError;
use shared_infrastructure::kafka::{KrafkaPublisher, dead_letter_source};

use crate::cli::RedriveArgs;
use crate::command::{self, serve};
use crate::config::WorkerSettings;
use crate::telemetry;

/// The line of one dead letter: where it is and what the headers say, `-` for a missing one.
fn line(entry: &RedriveEntry) -> String {
    let text = |value: &Option<String>| value.as_deref().unwrap_or("-").to_owned();
    let line = format!(
        "{}[{}]@{} event_id={} type={} class={} attempts={}",
        entry.topic,
        entry.position.0,
        entry.position.1,
        text(&entry.event_id),
        text(&entry.event_type),
        text(&entry.error_class),
        text(&entry.attempts),
    );
    match &entry.omitted {
        Some(Omitted {
            bytes,
            source: (topic, partition, offset),
        }) => format!("{line} payload_omitted={bytes} source={topic}[{partition}]@{offset}"),
        None => line,
    }
}

/// The summary of a redrive.
fn redriven(report: &RedriveReport) -> String {
    let summary = format!("redriven {} message(s)", report.republished);
    if report.skipped == 0 {
        summary
    } else {
        format!("{summary}, skipped {} without a value", report.skipped)
    }
}

/// What the command prints: a line per message and a summary.
fn render(report: &RedriveReport, dry_run: bool) -> String {
    let mut lines: Vec<String> = report.entries.iter().map(line).collect();
    lines.push(if dry_run {
        format!("listed {} message(s)", report.entries.len())
    } else {
        redriven(report)
    });
    if dry_run && report.never_committed {
        lines.push(
            "the redrive group holds no committed offset: a redrive starts at the oldest record, \
             may publish records that were redriven before, and needs --from-oldest"
                .to_owned(),
        );
    }
    lines.join("\n")
}

/// The consumer group of the redrive of the consumer group `consumer_group`.
pub(crate) fn group(consumer_group: &str) -> String {
    format!("{consumer_group}.redrive")
}

/// Reads the dead-letter topic and, unless it is a dry run, republishes what it read.
async fn execute(settings: &WorkerSettings, args: &RedriveArgs) -> Result<RedriveReport, BoxError> {
    let group = group(&settings.kafka.consumer_group);
    let source = dead_letter_source(
        settings.client.clone(),
        &group,
        &dead_letter_topic(&args.topic),
    );
    let publisher = KrafkaPublisher::new(settings.client.clone());
    let request = RedriveRequest {
        limit: usize::try_from(args.limit).unwrap_or(usize::MAX),
        dry_run: args.dry_run,
        from_oldest: args.from_oldest,
    };
    Ok(redrive(&source, &publisher, request).await?)
}

fn start(settings: &WorkerSettings, args: &RedriveArgs) -> Result<RedriveReport, BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(execute(settings, args));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    outcome
}

/// Lists or redrives the dead letters: 0 on success, 1 on a failure and 2 for an invalid
/// configuration.
pub fn run(args: &RedriveArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let settings = match WorkerSettings::from_args(&args.worker) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    finish(start(&settings, args), args.dry_run, stdout, stderr)
}

/// Prints the outcome of the redrive and returns the exit status.
fn finish(
    outcome: Result<RedriveReport, BoxError>,
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(report) => writeln!(stdout, "{}", render(&report, dry_run)).map_or_else(
            |error| command::failure(&error, stderr),
            |()| ExitCode::SUCCESS,
        ),
        Err(error) => command::failure(&*error, stderr),
    }
}

#[cfg(test)]
mod tests;
