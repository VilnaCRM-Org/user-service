//! `service reap [--before]`: one run that deletes the expired rows of every table with a time to
//! live, in bounded batches, and exits.
//!
//! Reads never depend on it: every query rejects an expired row by its own predicate. The run is a
//! Kubernetes `CronJob` that never overlaps itself, so it takes no lock. A table that fails is
//! reported and the others still run; the exit status is then 1. The count of every table is a log
//! entry (`reaped`), and a one-shot process has no scrape, so the counts are not a metric.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use oauth_infrastructure::persistence::reaper::PgOAuthReaper;
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::persistence::connect_lazy_as;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use user_application::command::reap_unconfirmed_accounts::{
    UnconfirmedAccountReaper, UnconfirmedAccountReaperPorts,
};
use user_infrastructure::persistence::account_removal::PgAccountRemover;
use user_infrastructure::persistence::reaper::{PgReaper, Retention};
use user_infrastructure::persistence::users::PgUserRepository;

use crate::bootstrap::deletion_cleanups;
use crate::cli::ReapArgs;
use crate::command::{self, REJECTED, serve};
use crate::config::WorkerSettings;
use crate::telemetry;

/// Rows one `DELETE` statement removes.
const BATCH: u32 = 1000;

/// Why `--before` is not usable.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BeforeError {
    /// `--before` is not an RFC 3339 instant.
    #[error("--before must be an RFC 3339 instant such as 2026-11-14T10:00:00Z")]
    Format,
    /// `--before` is later than now, so it would remove rows that have not expired.
    #[error("--before must not be in the future")]
    Future,
}

/// The instant that rows must have ended before: `--before`, or `now`.
///
/// # Errors
///
/// [`BeforeError`] when the text is not an RFC 3339 instant or lies after `now`.
pub fn before(text: Option<&str>, now: OffsetDateTime) -> Result<OffsetDateTime, BeforeError> {
    let Some(text) = text else {
        return Ok(now);
    };
    let instant =
        OffsetDateTime::parse(text, &Rfc3339).map_err(|_unparsable| BeforeError::Format)?;
    if instant > now {
        return Err(BeforeError::Future);
    }
    Ok(instant)
}

/// The outcome of a table, as text for the failure.
type Outcome = (&'static str, Result<u64, String>);

/// What a run did: a line per table and the tables that failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    /// The lines for standard output.
    pub lines: Vec<String>,
    /// The tables whose deletion failed.
    pub failed: Vec<&'static str>,
}

fn log_reaped(table: &str, deleted: u64) {
    tracing::info!(table, deleted, "reaped");
}

fn log_failed(table: &str, error: &str) {
    tracing::error!(table, error, "reap failed");
}

/// Logs the outcome of one table and returns its line of the summary.
fn line(table: &str, outcome: &Result<u64, String>) -> String {
    match outcome {
        Ok(deleted) => {
            log_reaped(table, *deleted);
            format!("{table}: {deleted}")
        }
        Err(error) => {
            log_failed(table, error);
            format!("{table}: failed")
        }
    }
}

/// Logs the outcome of every table and builds the summary.
#[must_use]
pub fn summarize(outcomes: &[Outcome]) -> Summary {
    let mut lines: Vec<String> = outcomes
        .iter()
        .map(|(table, outcome)| line(table, outcome))
        .collect();
    let total = outcomes
        .iter()
        .filter_map(|(_table, outcome)| outcome.as_ref().ok())
        .fold(0_u64, |sum, deleted| sum.saturating_add(*deleted));
    lines.push(format!("reaped {total} row(s)"));
    let failed = outcomes
        .iter()
        .filter(|(_table, outcome)| outcome.is_err())
        .map(|(table, _outcome)| *table)
        .collect();
    Summary { lines, failed }
}

/// The windows of the deployment: a published outbox row is kept for the configured days.
fn retention(settings: &WorkerSettings) -> Retention {
    Retention {
        outbox_published: Duration::from_hours(
            24 * u64::from(settings.kafka.outbox_retention_days),
        ),
    }
}

/// The name that the removal of the unconfirmed accounts has in the summary.
pub const UNCONFIRMED_ACCOUNTS: &str = "unconfirmed_accounts";

/// The reaper of the accounts that nobody confirmed: the removal of an account of the deletion by
/// its owner, with the same cleanups, and no cache to forget.
fn account_reaper(pool: &PgPool, settings: &WorkerSettings) -> UnconfirmedAccountReaper {
    UnconfirmedAccountReaper::new(UnconfirmedAccountReaperPorts {
        accounts: Arc::new(PgUserRepository::new(pool.clone())),
        remover: Arc::new(PgAccountRemover::uncached(pool.clone())),
        cleanups: deletion_cleanups(),
        clock: Arc::new(SystemClock),
        ids: Arc::new(UuidV7Generator),
        events_topic: settings.kafka.events_topic.clone(),
    })
}

/// Removes the accounts that are unconfirmed past `UNCONFIRMED_ACCOUNT_TTL` and reports them as one
/// table.
async fn reap_accounts(
    settings: &WorkerSettings,
    pool: &PgPool,
    before: OffsetDateTime,
) -> Outcome {
    let removed = account_reaper(pool, settings)
        .reap(
            SystemTime::from(before),
            settings.kafka.unconfirmed_account_ttl,
        )
        .await;
    let outcome = removed.map_err(|error| {
        tracing::error!(error = ?error, "the unconfirmed accounts could not be removed");
        error.to_string()
    });
    (UNCONFIRMED_ACCOUNTS, outcome)
}

/// Clears every table that has a time to live of the rows that ended before `before`, and removes
/// the accounts that stayed unconfirmed for too long.
async fn execute(
    settings: &WorkerSettings,
    before: OffsetDateTime,
) -> Result<Vec<Outcome>, BoxError> {
    let pool = connect_lazy_as(&settings.database, "reaper")?;
    let user = PgReaper::new(pool.clone(), retention(settings), BATCH)
        .reap(before)
        .await;
    let oauth = PgOAuthReaper::new(pool.clone(), BATCH).reap(before).await;
    let readable = |(table, outcome): (&'static str, Result<u64, sqlx::Error>)| {
        (table, outcome.map_err(|error| error.to_string()))
    };
    let mut outcomes: Vec<Outcome> = user.into_iter().chain(oauth).map(readable).collect();
    outcomes.push(reap_accounts(settings, &pool, before).await);
    Ok(outcomes)
}

fn start(settings: &WorkerSettings, before: OffsetDateTime) -> Result<Vec<Outcome>, BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(execute(settings, before));
    runtime.shutdown_timeout(Duration::from_secs(1));
    outcome
}

/// Reaps and prints a line per table: 0 when every table was cleared, 1 when one failed and 2 for
/// an invalid `--before` or configuration.
pub fn run(args: &ReapArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let now = OffsetDateTime::from(clock.now());
    let instant = match before(args.before.as_deref(), now) {
        Ok(instant) => instant,
        Err(error) => {
            let _written = writeln!(stderr, "error: {error}");
            return ExitCode::from(REJECTED);
        }
    };
    let settings = match WorkerSettings::from_args(&args.worker) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    finish(start(&settings, instant), stdout, stderr)
}

/// Prints the outcome of the run and returns the exit status.
fn finish(
    outcome: Result<Vec<Outcome>, BoxError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(outcomes) => report(&summarize(&outcomes), stdout, stderr),
        Err(error) => command::failure(&*error, stderr),
    }
}

fn report(summary: &Summary, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let printed = writeln!(stdout, "{}", summary.lines.join("\n"));
    if let Err(error) = printed {
        return command::failure(&error, stderr);
    }
    if summary.failed.is_empty() {
        return ExitCode::SUCCESS;
    }
    let _written = writeln!(
        stderr,
        "error: reap failed for {}",
        summary.failed.join(", ")
    );
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests;
