//! The migrations embedded in the binary and the rule that they run over a direct connection.
//!
//! The migrator of sqlx takes an advisory lock for the whole run, and a lock is session state: a
//! pooler in transaction mode would hand the unlock to another server connection. Migrations
//! therefore never go through the pooler (`DATABASE_MIGRATION_URL`).

use sqlx::postgres::PgConnectOptions;
use std::str::FromStr as _;

/// Every migration of the `migrations/` directory at the workspace root, embedded at compile time.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../../migrations");

/// The first DNS label of the host names that stand for the pooler: the compose service `pooler`
/// and the usual `pgbouncer`.
const POOLER_LABELS: [&str; 2] = ["pooler", "pgbouncer"];

/// Why a URL cannot be used to migrate.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MigrationUrlError {
    /// The URL is not a valid PostgreSQL URL.
    #[error("the migration URL is not a valid PostgreSQL URL")]
    Invalid,
    /// The host of the URL is the pooler: migrations need a direct connection.
    #[error("the migration URL names the pooler; migrate over a direct connection")]
    Pooler,
}

/// Accepts `url` for a migration run when its host is not the pooler.
///
/// # Errors
///
/// [`MigrationUrlError::Invalid`] when `url` does not parse, [`MigrationUrlError::Pooler`] when its
/// host (or the first DNS label of it) is `pooler` or `pgbouncer`, in any letter case.
pub fn ensure_direct_url(url: &str) -> Result<(), MigrationUrlError> {
    let options = PgConnectOptions::from_str(url).map_err(|_error| MigrationUrlError::Invalid)?;
    let host = options.get_host().to_ascii_lowercase();
    let label = host.split('.').next().unwrap_or_default();
    if POOLER_LABELS.contains(&label) {
        return Err(MigrationUrlError::Pooler);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
