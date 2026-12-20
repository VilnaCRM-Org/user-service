//! The migrations embedded in the binary and the rule that they run over a direct connection.
//!
//! The migrator of sqlx takes an advisory lock for the whole run, and a lock is session state: a
//! pooler in transaction mode would hand the unlock to another server connection. Migrations
//! therefore never go through the pooler (`DATABASE_MIGRATION_URL`).
//!
//! The detection of a pooler URL lives here and is shared: the migrator refuses it, and the
//! configuration refuses a statement cache of 0 behind it ([`goes_through_pooler`]). A deployment
//! states the fact with `DATABASE_POOLED`, which overrides the guess from the host and the port
//! ([`is_pooled`]).

use sqlx::postgres::PgConnectOptions;
use std::str::FromStr as _;

/// Every migration of the `migrations/` directory at the workspace root, embedded at compile time.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../../migrations");

/// What a DNS label of the host contains when it stands for the pooler: the compose service
/// `pooler`, the `CloudNativePG` `<cluster>-pooler-rw` services and the usual `pgbouncer`.
const POOLER_MARKERS: [&str; 2] = ["pooler", "pgbouncer"];

/// The port `PgBouncer` listens on by default.
const POOLER_PORT: u16 = 6432;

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

/// Whether `url` goes through the pooler: a DNS label of its host contains `pooler` or
/// `pgbouncer` (in any letter case), or its port is 6432, the port of `PgBouncer`.
///
/// # Errors
///
/// [`MigrationUrlError::Invalid`] when `url` does not parse.
pub fn goes_through_pooler(url: &str) -> Result<bool, MigrationUrlError> {
    let options = PgConnectOptions::from_str(url).map_err(|_error| MigrationUrlError::Invalid)?;
    let host = options.get_host().to_ascii_lowercase();
    let names_pooler = host
        .split('.')
        .any(|label| POOLER_MARKERS.iter().any(|marker| label.contains(marker)));
    Ok(names_pooler || options.get_port() == POOLER_PORT)
}

/// Whether `url` goes through the pooler: `declared` (`DATABASE_POOLED`) when the deployment states
/// it, the guess of [`goes_through_pooler`] otherwise.
///
/// # Errors
///
/// [`MigrationUrlError::Invalid`] when `url` does not parse.
pub fn is_pooled(url: &str, declared: Option<bool>) -> Result<bool, MigrationUrlError> {
    let guessed = goes_through_pooler(url)?;
    Ok(declared.unwrap_or(guessed))
}

/// Accepts `url` for a migration run when it does not go through the pooler.
///
/// # Errors
///
/// [`MigrationUrlError::Invalid`] when `url` does not parse, [`MigrationUrlError::Pooler`] when
/// [`goes_through_pooler`] holds for it.
pub fn ensure_direct_url(url: &str) -> Result<(), MigrationUrlError> {
    ensure_direct(url, None)
}

/// Accepts `url` for a migration run when it does not go through the pooler, as [`is_pooled`]
/// decides with `declared`.
///
/// # Errors
///
/// [`MigrationUrlError::Invalid`] when `url` does not parse, [`MigrationUrlError::Pooler`] when
/// the URL goes through the pooler.
pub fn ensure_direct(url: &str, declared: Option<bool>) -> Result<(), MigrationUrlError> {
    if is_pooled(url, declared)? {
        return Err(MigrationUrlError::Pooler);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
