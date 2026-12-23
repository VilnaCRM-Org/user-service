//! The advisory lock of the migrator, taken without ever waiting long for it.
//!
//! A session that waits in `pg_advisory_lock` holds a snapshot, and `CREATE INDEX CONCURRENTLY` of
//! the migrator that holds the lock waits for that snapshot. When the wait outlives
//! `deadlock_timeout` (1 second), PostgreSQL ends the deadlock by cancelling the build. So the lock
//! is asked for in attempts that end below it, and the session holds it from the first migration to
//! the last: taking it again inside sqlx then succeeds at once. The session is also the one that
//! builds, so the lock of a killed run stays until its build has ended.

use std::error::Error as _;
use std::time::Duration;

use sqlx::PgConnection;
use sqlx::error::DatabaseError;
use sqlx::migrate::{Migrate as _, MigrateError};
use tokio::time::Instant;

/// `lock_not_available`: the attempt ended at its `lock_timeout`.
const LOCK_NOT_AVAILABLE: &str = "55P03";

/// Takes the lock on `connection`, a direct one, trying for as long as one statement of the
/// session may run.
///
/// # Errors
///
/// Returns the error of the database, or the lock timeout of the last attempt.
pub(super) async fn acquire(connection: &mut PgConnection) -> Result<(), MigrateError> {
    let milliseconds: i64 = sqlx::query_scalar(
        "SELECT setting::bigint FROM pg_settings WHERE name = 'statement_timeout'",
    )
    .fetch_one(&mut *connection)
    .await?;
    let patience = Duration::from_millis(milliseconds.unsigned_abs());
    sqlx::query("SET lock_timeout = 500")
        .execute(&mut *connection)
        .await?;
    let started = Instant::now();
    while let Err(error) = connection.lock().await {
        if !is_busy(&error) || started.elapsed() >= patience {
            return Err(error);
        }
    }
    reset_wait(connection).await
}

/// Lets the statements of `connection` wait for a lock until the statement timeout ends them.
pub(super) async fn wait_without_limit(connection: &mut PgConnection) -> Result<(), MigrateError> {
    sqlx::query("SET lock_timeout = 0")
        .execute(connection)
        .await?;
    Ok(())
}

/// Gives `connection` its configured `lock_timeout` again.
pub(super) async fn reset_wait(connection: &mut PgConnection) -> Result<(), MigrateError> {
    sqlx::query("RESET lock_timeout")
        .execute(connection)
        .await?;
    Ok(())
}

fn is_busy(error: &MigrateError) -> bool {
    error
        .source()
        .and_then(|source| source.downcast_ref::<sqlx::Error>())
        .and_then(sqlx::Error::as_database_error)
        .and_then(DatabaseError::code)
        .as_deref()
        == Some(LOCK_NOT_AVAILABLE)
}
