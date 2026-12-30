//! `service migrate` and `service migrate revert`: wait for the database, then apply every pending
//! migration or revert the most recently applied one. Output is plain text.

use std::error::Error;
use std::fmt;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

use shared_infrastructure::persistence::{MIGRATOR, connect_lazy_as};
use sqlx::migrate::{Migrate as _, Migration, Migrator};
use sqlx::pool::PoolConnection;
use sqlx::{ConnectOptions as _, PgConnection, PgPool, Postgres};
use tokio::runtime::Runtime;
use tokio::time::Instant;

use crate::cli::{MigrateAction, MigrateArgs};
use crate::command::{self, REJECTED};
use crate::config::{ConfigErrors, MigrateSettings};

mod indexes;
mod lock;
mod versions;

/// Pause between two attempts to reach the database.
const ATTEMPT_INTERVAL: Duration = Duration::from_secs(1);

/// The exit status for an index that stays invalid until somebody repairs it.
const INVALID_INDEX: u8 = 3;

/// Applies the pending migrations or, with the action `revert`, reverts the most recent one.
///
/// Applying prints `applied <n> migration(s)` and then fails when an index of the schema was left
/// invalid. Applied migrations that are newer than this release are left as they are and named on
/// `stderr`; reverting refuses while there is one. Reverting prints `reverted <version>` or
/// `nothing to revert`.
///
/// Returns 0 on success, 1 when the database stays unreachable or a migration fails, 3 when an
/// index is invalid (the error is printed as `error: <message>`) and 2 for an invalid
/// configuration, which is reported as one line `<VARIABLE>: <reason>` per problem.
pub fn run(args: &MigrateArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let outcome = match MigrateSettings::from_args(args) {
        Ok(settings) => execute(&settings, args.action, stdout, stderr).map_err(Failure::Run),
        Err(errors) => Err(Failure::Rejected(errors)),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Run(error)) => run_failure(&*error, stderr),
        Err(Failure::Rejected(errors)) => reject(&errors, stderr)
            .map_or_else(|error| command::failure(&error, stderr), |()| rejected()),
    }
}

enum Failure {
    Run(Box<dyn Error>),
    Rejected(ConfigErrors),
}

/// Prints the error of a run. An invalid index has a status of its own: a retry cannot help, so
/// the Job of the chart gives up at once.
fn run_failure(error: &(dyn Error + 'static), stderr: &mut dyn Write) -> ExitCode {
    let status = command::failure(error, stderr);
    if error.is::<InvalidIndexes>() {
        ExitCode::from(INVALID_INDEX)
    } else {
        status
    }
}

fn rejected() -> ExitCode {
    ExitCode::from(REJECTED)
}

fn reject(errors: &ConfigErrors, stderr: &mut dyn Write) -> io::Result<()> {
    for problem in errors.problems() {
        writeln!(stderr, "{}: {}", problem.variable, problem.reason)?;
    }
    Ok(())
}

fn execute(
    settings: &MigrateSettings,
    action: Option<MigrateAction>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    // The report goes through `dyn Write` values that cannot cross threads, so the asynchronous
    // parts are small futures driven one at a time and every line is written between them.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let pool = connect_lazy_as(&settings.database, "migrate")?;
    let wait = Wait {
        attempts: settings.wait_timeout.as_secs().max(1),
        timeout: settings.wait_timeout,
        limit: settings.database.acquire_timeout,
    };
    wait_for_database(&runtime, &pool, wait, stderr)?;
    match action {
        None => {
            let applied = runtime.block_on(apply(&pool, &MIGRATOR))?;
            if let Some(notice) = versions::notice(&applied.newer) {
                writeln!(stderr, "{notice}")?;
            }
            writeln!(stdout, "applied {} migration(s)", applied.count)?;
            check_indexes(&runtime, &pool, stderr)?;
        }
        Some(MigrateAction::Revert) => {
            let version = runtime.block_on(revert(&pool, &MIGRATOR))?;
            report_revert(version, stdout)?;
        }
    }
    Ok(())
}

/// The indexes that `migrate` found invalid, as the text that says how to repair them.
#[derive(Debug)]
struct InvalidIndexes(String);

impl fmt::Display for InvalidIndexes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for InvalidIndexes {}

/// Reports every index that is still being built and fails when one was left invalid.
fn check_indexes(
    runtime: &Runtime,
    pool: &PgPool,
    stderr: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    let found = runtime.block_on(indexes::invalid(pool))?;
    for index in found.iter().filter(|index| index.building) {
        let notice = indexes::in_progress_message(index);
        writeln!(stderr, "{notice}")?;
    }
    indexes::repair_message(&found)
        .map_or_else(|| Ok(()), |message| Err(InvalidIndexes(message).into()))
}

/// Writes `reverted <version>` or `nothing to revert`.
fn report_revert(version: Option<i64>, stdout: &mut dyn Write) -> io::Result<()> {
    match version {
        Some(version) => writeln!(stdout, "reverted {version}"),
        None => writeln!(stdout, "nothing to revert"),
    }
}

/// Tries to open a connection, one attempt per second, until the wait timeout has elapsed, and
/// reports every failed attempt on `stderr`. The error of the last attempt is returned.
///
/// The timeout is a deadline measured from the first attempt: an attempt is limited to the time
/// left, and no attempt starts once the deadline has passed. A wait shorter than a second still
/// makes one attempt. An attempt is one connection, not a pool acquisition: a pool retries until
/// its own timeout, so the attempts would no longer be a second apart. Each attempt lasts at most
/// `Wait::limit`.
fn wait_for_database(
    runtime: &Runtime,
    pool: &PgPool,
    wait: Wait,
    stderr: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    for number in 1..wait.attempts {
        let limit = wait.limit.min(time_left(started, wait.timeout));
        let Err(error) = attempt(runtime, pool, limit, number, stderr) else {
            return Ok(());
        };
        runtime.block_on(tokio::time::sleep(
            ATTEMPT_INTERVAL.min(time_left(started, wait.timeout)),
        ));
        if time_left(started, wait.timeout).is_zero() {
            return Err(error);
        }
    }
    let limit = wait.limit.min(time_left(started, wait.timeout));
    attempt(runtime, pool, limit, wait.attempts, stderr)
}

fn time_left(started: Instant, timeout: Duration) -> Duration {
    timeout.saturating_sub(started.elapsed())
}

#[derive(Clone, Copy)]
struct Wait {
    /// The most attempts that fit into `timeout`, one per second, and at least one.
    attempts: u64,
    timeout: Duration,
    limit: Duration,
}

fn attempt(
    runtime: &Runtime,
    pool: &PgPool,
    limit: Duration,
    number: u64,
    stderr: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    let options = pool.connect_options();
    let connecting = tokio::time::timeout(limit, options.connect());
    let error = match runtime.block_on(connecting) {
        Ok(Ok(_connection)) => return Ok(()),
        Ok(Err(error)) => error,
        Err(_elapsed) => sqlx::Error::Io(io::Error::new(
            io::ErrorKind::TimedOut,
            "the connection attempt timed out",
        )),
    };
    writeln!(stderr, "waiting for database (attempt {number}): {error}")?;
    Err(error.into())
}

/// What [`apply`] did and found.
#[derive(Debug)]
pub struct Applied {
    /// How many migrations were applied.
    pub count: usize,
    /// The applied versions that are newer than every migration of the migrator: a newer release
    /// applied them before a rollback. They stay as they are.
    pub newer: Vec<i64>,
}

/// Applies every pending migration of `migrator`.
///
/// # Errors
///
/// Returns the error of the database or of a migration, and an error for an applied version that
/// `migrator` does not know, unless it is newer than its newest one.
pub async fn apply(pool: &PgPool, migrator: &Migrator) -> Result<Applied, Box<dyn Error>> {
    let mut connection = migrator_connection(pool).await?;
    connection
        .ensure_migrations_table(&migrator.table_name)
        .await?;
    let applied = connection
        .list_applied_migrations(&migrator.table_name)
        .await?;
    let newer = versions::newer(&applied, migrator)?;
    let migrator = &versions::accepting_unknown(migrator);
    for migration in migrator.iter().filter(|migration| {
        !migration.migration_type.is_down_migration()
            && applied.iter().all(|done| done.version != migration.version)
    }) {
        run_up_to(&mut connection, migrator, migration).await?;
    }
    // Compares the checksum of every known migration with the applied one.
    migrator.run(&mut *connection).await?;
    let after = connection
        .list_applied_migrations(&migrator.table_name)
        .await?
        .len();
    Ok(Applied {
        count: after.saturating_sub(applied.len()),
        newer,
    })
}

/// The one connection that migrates, holding the lock of the migrator. It is closed when it is
/// dropped, which releases the lock.
async fn migrator_connection(pool: &PgPool) -> Result<PoolConnection<Postgres>, Box<dyn Error>> {
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    lock::acquire(&mut connection).await?;
    Ok(connection)
}

/// Applies `migration` and every pending one before it.
///
/// A migration outside a transaction builds an index concurrently or backfills in batches: it
/// blocks no reader or writer while it waits for a lock, and a wait that is cut short leaves an
/// invalid index. It runs without a lock timeout, so that only the statement timeout bounds it.
async fn run_up_to(
    connection: &mut PgConnection,
    migrator: &Migrator,
    migration: &Migration,
) -> Result<(), Box<dyn Error>> {
    if migration.no_tx {
        lock::wait_without_limit(connection).await?;
    }
    migrator.run_to(migration.version, &mut *connection).await?;
    lock::reset_wait(connection).await?;
    Ok(())
}

/// Reverts the most recently applied migration of `migrator` and returns its version, or `None`
/// when no migration is applied.
///
/// # Errors
///
/// Returns the error of the database or of the down migration, and an error, before anything is
/// reverted, when a version is applied that `migrator` does not know.
pub async fn revert(pool: &PgPool, migrator: &Migrator) -> Result<Option<i64>, Box<dyn Error>> {
    let mut connection = migrator_connection(pool).await?;
    connection
        .ensure_migrations_table(&migrator.table_name)
        .await?;
    let applied = connection
        .list_applied_migrations(&migrator.table_name)
        .await?;
    let Some(latest) = applied.last() else {
        return Ok(None);
    };
    // `undo` reverts every applied version above its target; the latest is the highest applied.
    migrator
        .undo(&mut *connection, latest.version.saturating_sub(1))
        .await?;
    Ok(Some(latest.version))
}

#[cfg(test)]
mod tests;
