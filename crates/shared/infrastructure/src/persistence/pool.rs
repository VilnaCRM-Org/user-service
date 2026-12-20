//! The PostgreSQL pool: lazy, pooler-safe and bounded by a statement timeout.

use std::str::FromStr as _;
use std::time::Duration;

use shared_domain::port::sampling::{PoolProbe, PoolUsage};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

/// Shortest `statement_timeout` the pool sends: PostgreSQL reads 0 as "no timeout", so anything
/// below one millisecond is raised to this value.
pub const MIN_STATEMENT_TIMEOUT: Duration = Duration::from_millis(1);

/// Longest `statement_timeout` the pool sends: 24 days. PostgreSQL stores the value as a 32-bit
/// count of milliseconds (about 24.8 days) and refuses a connection that asks for more.
pub const MAX_STATEMENT_TIMEOUT: Duration = Duration::from_hours(24 * 24);

/// The statement cache of a connection when nothing is configured.
///
/// It is the default of sqlx and no more than the `max_prepared_statements = 100` that the compose
/// `PgBouncer` sets and that the pooler of the platform must set (see `docs/operations.md`).
pub const DEFAULT_STATEMENT_CACHE_CAPACITY: usize = 100;

/// Settings of the PostgreSQL pool.
///
/// `url` carries the password: never format a value of this type with `{:?}` and never log it.
#[derive(Debug, Clone)]
pub struct PostgresSettings {
    /// `postgres://` or `postgresql://` URL of the database.
    pub url: String,
    /// Upper bound of open connections.
    pub max_connections: u32,
    /// Connections the pool keeps open while it is idle; 0 opens them on demand only. Never above
    /// `max_connections`.
    pub min_connections: u32,
    /// Whether the pool pings a connection that was idle before it hands it out. The ping costs one
    /// round trip per acquisition and finds a connection that the pooler or the server closed.
    pub test_before_acquire: bool,
    /// How many prepared statements each connection keeps. 0 sends every statement through the
    /// unnamed prepared statement. Behind `PgBouncer` in transaction mode a value above 0 needs
    /// `PgBouncer` 1.21 or later with `max_prepared_statements` set to at least this value.
    pub statement_cache_capacity: usize,
    /// How long a caller waits for a free connection.
    pub acquire_timeout: Duration,
    /// `statement_timeout` set on every connection; [`connect_lazy`] keeps it between
    /// [`MIN_STATEMENT_TIMEOUT`] and [`MAX_STATEMENT_TIMEOUT`].
    pub statement_timeout: Duration,
}

/// Builds the pool without opening a connection, so the service starts while the database is down.
///
/// The pool is safe behind `PgBouncer` in transaction mode because `PgBouncer` 1.21 and later tracks
/// the protocol-level prepared statements of each client: with `max_prepared_statements` above 0 it
/// prepares a named statement again on whichever server connection serves the next transaction, and
/// it does so after a server connection was replaced. The statement cache of sqlx is therefore on,
/// with `settings.statement_cache_capacity` statements per connection, which must not exceed
/// `max_prepared_statements`; a capacity of 0 turns the cache off and sends every statement through
/// the unnamed prepared statement.
///
/// # Errors
///
/// Returns the parse error when `settings.url` is not a valid PostgreSQL URL.
pub fn connect_lazy(settings: &PostgresSettings) -> Result<PgPool, sqlx::Error> {
    let timeout = statement_timeout_millis(settings.statement_timeout);
    let options = PgConnectOptions::from_str(&settings.url)?
        .statement_cache_capacity(settings.statement_cache_capacity)
        .options([("statement_timeout", timeout)]);
    Ok(PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .min_connections(settings.min_connections.min(settings.max_connections))
        .test_before_acquire(settings.test_before_acquire)
        .acquire_timeout(settings.acquire_timeout)
        .connect_lazy_with(options))
}

/// How full a pool is, read from the pool itself: no connection is opened or borrowed to ask.
#[derive(Debug, Clone)]
pub struct PgPoolProbe {
    pool: PgPool,
}

impl PgPoolProbe {
    /// A probe of `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl PoolProbe for PgPoolProbe {
    fn usage(&self) -> PoolUsage {
        PoolUsage {
            max: self.pool.options().get_max_connections(),
            open: self.pool.size(),
            idle: u32::try_from(self.pool.num_idle()).unwrap_or(u32::MAX),
        }
    }
}

/// The `statement_timeout` value in whole milliseconds, never 0 and never above the maximum.
fn statement_timeout_millis(timeout: Duration) -> String {
    timeout
        .clamp(MIN_STATEMENT_TIMEOUT, MAX_STATEMENT_TIMEOUT)
        .as_millis()
        .to_string()
}

#[cfg(test)]
mod tests;
