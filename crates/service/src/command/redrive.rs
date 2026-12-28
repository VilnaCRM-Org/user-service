//! `service redrive [--topic] [--limit] [--dry-run] [--from-oldest]`: lists the dead letters of a
//! topic, or puts them back on it.

use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

use shared_application::consumer::dead_letter::dead_letter_topic;
use shared_application::consumer::{RedriveEntry, RedriveReport, RedriveRequest, redrive};
use shared_domain::BoxError;
use shared_infrastructure::kafka::{KafkaSettings, KrafkaPublisher, dead_letter_source};

use crate::cli::RedriveArgs;
use crate::command::{self, serve, worker};
use crate::config::Config;
use crate::telemetry;

/// The line of one dead letter: where it is and what the headers say, `-` for a missing one.
fn line(entry: &RedriveEntry) -> String {
    let text = |value: &Option<String>| value.as_deref().unwrap_or("-").to_owned();
    format!(
        "{}[{}]@{} event_id={} type={} class={} attempts={}",
        entry.topic,
        entry.position.0,
        entry.position.1,
        text(&entry.event_id),
        text(&entry.event_type),
        text(&entry.error_class),
        text(&entry.attempts),
    )
}

/// What the command prints: a line per message and a summary.
fn render(report: &RedriveReport, dry_run: bool) -> String {
    let mut lines: Vec<String> = report.entries.iter().map(line).collect();
    lines.push(if dry_run {
        format!("listed {} message(s)", report.entries.len())
    } else {
        format!("redriven {} message(s)", report.republished)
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
async fn execute(
    config: &Config,
    kafka: &KafkaSettings,
    topic: Option<&str>,
    request: RedriveRequest,
) -> Result<RedriveReport, BoxError> {
    let messaging = &config.messaging;
    let source = dead_letter_source(
        kafka.clone(),
        &group(&messaging.consumer_group),
        &dead_letter_topic(topic.unwrap_or(&messaging.events_topic)),
    );
    let publisher = KrafkaPublisher::new(kafka.clone());
    Ok(redrive(&source, &publisher, request).await?)
}

fn start(
    config: &Config,
    kafka: &KafkaSettings,
    topic: Option<&str>,
    request: RedriveRequest,
) -> Result<RedriveReport, BoxError> {
    telemetry::init(&config.log_level, std::io::stderr)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(execute(config, kafka, topic, request));
    runtime.shutdown_timeout(Duration::from_secs(1));
    outcome
}

/// Lists or redrives the dead letters: 0 on success, 1 on a failure and 2 for an invalid
/// configuration.
pub(crate) fn run(args: RedriveArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let request = RedriveRequest {
        limit: usize::try_from(args.limit).unwrap_or(usize::MAX),
        dry_run: args.dry_run,
        from_oldest: args.from_oldest,
    };
    let (config, kafka) = match worker::settings(args.service) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    let outcome = start(&config, &kafka, args.topic.as_deref(), request);
    finish(outcome, request.dry_run, stdout, stderr)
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
