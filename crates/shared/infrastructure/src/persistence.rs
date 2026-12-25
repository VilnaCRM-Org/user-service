//! PostgreSQL access: the pool, the unit of work and the migrations embedded in the binary.
//!
//! Every adapter of this module is safe behind `PgBouncer` in transaction mode (`make pooler-safety`
//! checks the sources): no source runs `SET`, `PREPARE`, `DEALLOCATE` or an advisory lock, so no
//! adapter depends on the state of a session. Two settings of the pool do reach the pooler:
//!
//! - the three timeouts of the pool (`statement_timeout`, `lock_timeout`,
//!   `idle_in_transaction_session_timeout`) travel as startup options, which `PgBouncer` accepts
//!   only when `track_extra_parameters` of the pooler lists all three;
//! - the statement cache of the pool is on and relies on the prepared-statement tracking of
//!   `PgBouncer` 1.21 and later (`max_prepared_statements`).

pub mod backlog;
pub mod key_fingerprints;
pub mod migrator;
pub mod outbox;
pub mod pool;
pub mod processed_messages;
pub mod sweep;
pub mod unit_of_work;

pub use migrator::{
    MIGRATOR, MigrationUrlError, ensure_direct, ensure_direct_url, goes_through_pooler, is_pooled,
};
pub use pool::{
    DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_LOCK_TIMEOUT,
    DEFAULT_MAX_LIFETIME, DEFAULT_STATEMENT_CACHE_CAPACITY, MAX_STATEMENT_TIMEOUT,
    MIN_STATEMENT_TIMEOUT, PostgresSettings, WEB_ROLE, connect_lazy, connect_lazy_as,
};
pub use unit_of_work::UnitOfWork;
