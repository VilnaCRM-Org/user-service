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

/// `lock_timeout` when nothing is configured.
///
/// A statement that waits for a lock this long is cancelled, so that a lock held by a stuck session
/// never queues the requests behind it for as long as the statement timeout allows each of them.
pub const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// `idle_in_transaction_session_timeout` when nothing is configured.
///
/// A session that holds a transaction open and sends nothing for this long is ended, which frees its
/// locks and its server connection. The longest transaction of the service, a relay batch, publishes
/// in far less.
pub const DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a connection may sit idle in the pool before it is closed, when nothing is configured.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_mins(5);

/// How long a connection lives before the pool replaces it, when nothing is configured.
pub const DEFAULT_MAX_LIFETIME: Duration = Duration::from_mins(30);

/// The role of the process that opens the pool when nothing names one: it is the `application_name`
/// suffix of the web process.
pub const WEB_ROLE: &str = "web";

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
    /// How long a connection may sit idle in the pool before it is closed.
    pub idle_timeout: Duration,
    /// How long a connection lives before the pool closes and replaces it.
    pub max_lifetime: Duration,
    /// `lock_timeout` set on every connection, kept between [`MIN_STATEMENT_TIMEOUT`] and
    /// [`MAX_STATEMENT_TIMEOUT`] like the statement timeout.
    pub lock_timeout: Duration,
    /// `idle_in_transaction_session_timeout` set on every connection, kept between
    /// [`MIN_STATEMENT_TIMEOUT`] and [`MAX_STATEMENT_TIMEOUT`].
    pub idle_in_transaction_timeout: Duration,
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
/// `max_prepared_statements`. A capacity of 0 turns the cache off and sends every statement through
/// the unnamed prepared statement, which `PgBouncer` in transaction mode does not track (08P01,
/// 26000 under a burst); the configuration refuses 0 for a URL that goes through the pooler.
///
/// The connections are named `user-service-web`; [`connect_lazy_as`] names them for another role.
///
/// # Errors
///
/// Returns the parse error when `settings.url` is not a valid PostgreSQL URL.
pub fn connect_lazy(settings: &PostgresSettings) -> Result<PgPool, sqlx::Error> {
    connect_lazy_as(settings, WEB_ROLE)
}

/// Builds the pool of the process `role`, as [`connect_lazy`] does.
///
/// The connections are named `user-service-<role>` in `pg_stat_activity` (`web`, `outbox-relay`,
/// `migrate`, ...), and the three timeouts of the settings are sent as startup options.
///
/// `PgBouncer` refuses a startup option that it does not track: `track_extra_parameters` of the
/// pooler must list `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`.
///
/// # Errors
///
/// Returns the parse error when `settings.url` is not a valid PostgreSQL URL.
pub fn connect_lazy_as(settings: &PostgresSettings, role: &str) -> Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(&settings.url)?
        .application_name(&format!("user-service-{role}"))
        .statement_cache_capacity(settings.statement_cache_capacity)
        .options([
            (
                "statement_timeout",
                timeout_millis(settings.statement_timeout),
            ),
            ("lock_timeout", timeout_millis(settings.lock_timeout)),
            (
                "idle_in_transaction_session_timeout",
                timeout_millis(settings.idle_in_transaction_timeout),
            ),
        ]);
    Ok(PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .min_connections(settings.min_connections.min(settings.max_connections))
        .test_before_acquire(settings.test_before_acquire)
        .acquire_timeout(settings.acquire_timeout)
        .idle_timeout(settings.idle_timeout)
        .max_lifetime(settings.max_lifetime)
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

/// A timeout option in whole milliseconds, never 0 (which disables it) and never above the maximum.
fn timeout_millis(timeout: Duration) -> String {
    timeout
        .clamp(MIN_STATEMENT_TIMEOUT, MAX_STATEMENT_TIMEOUT)
        .as_millis()
        .to_string()
}

#[cfg(test)]
mod tests;
