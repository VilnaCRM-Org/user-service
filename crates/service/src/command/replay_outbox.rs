//! `service replay-outbox --from --to`: publishes again the published outbox rows of a time range.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::port::outbox::OutboxStore as _;
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::kafka::KrafkaPublisher;
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::persistence::outbox::PgOutboxStore;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::cli::ReplayArgs;
use crate::command::{self, REJECTED, serve};
use crate::config::WorkerSettings;
use crate::telemetry;

/// Why the range of the command is not usable.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RangeError {
    /// `--from` is not an RFC 3339 instant.
    #[error("--from must be an RFC 3339 instant such as 2026-11-14T10:00:00Z")]
    From,
    /// `--to` is not an RFC 3339 instant.
    #[error("--to must be an RFC 3339 instant such as 2026-11-14T10:00:00Z")]
    To,
    /// `--from` is after `--to`.
    #[error("--from must not be after --to")]
    Order,
}

fn instant(text: &str) -> Option<SystemTime> {
    OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .map(SystemTime::from)
}

/// The instants of `--from` and `--to`.
///
/// # Errors
///
/// [`RangeError`] when one is not an RFC 3339 instant or `--from` is after `--to`.
pub fn range(args: &ReplayArgs) -> Result<(SystemTime, SystemTime), RangeError> {
    let from = instant(&args.from).ok_or(RangeError::From)?;
    let to = instant(&args.to).ok_or(RangeError::To)?;
    if from > to {
        return Err(RangeError::Order);
    }
    Ok((from, to))
}

/// Republishes the rows and returns how many.
async fn replay(
    settings: &WorkerSettings,
    from: SystemTime,
    to: SystemTime,
) -> Result<u64, BoxError> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = PgOutboxStore::new(connect_lazy_as(&settings.database, "replay-outbox")?, clock);
    let publisher = KrafkaPublisher::new(settings.client.clone());
    Ok(store.replay(from, to, &publisher).await?)
}

fn execute(settings: &WorkerSettings, from: SystemTime, to: SystemTime) -> Result<u64, BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(replay(settings, from, to));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    outcome
}

/// Republishes and prints `replayed <n> message(s)`: 0 on success, 1 on a failure and 2 for an
/// invalid range or configuration.
pub fn run(args: &ReplayArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let (from, to) = match range(args) {
        Ok(range) => range,
        Err(error) => return rejected(&error, stderr),
    };
    let settings = match WorkerSettings::from_args(&args.worker) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    finish(execute(&settings, from, to), stdout, stderr)
}

/// Prints the outcome of the replay and returns the exit status.
fn finish(
    outcome: Result<u64, BoxError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(count) => writeln!(stdout, "replayed {count} message(s)").map_or_else(
            |error| command::failure(&error, stderr),
            |()| ExitCode::SUCCESS,
        ),
        Err(error) => command::failure(&*error, stderr),
    }
}

fn rejected(error: &RangeError, stderr: &mut dyn Write) -> ExitCode {
    let _written = writeln!(stderr, "error: {error}");
    ExitCode::from(REJECTED)
}

#[cfg(test)]
mod tests;
