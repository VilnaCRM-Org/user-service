//! PostgreSQL access: the pool, the unit of work and the migrations embedded in the binary.
//!
//! Every adapter of this module is safe behind `PgBouncer` in transaction mode (`make pooler-safety`
//! checks the sources): no session state, no named prepared statement, no advisory lock.

pub mod backlog;
pub mod migrator;
pub mod outbox;
pub mod pool;
pub mod processed_messages;
pub mod sweep;
pub mod unit_of_work;

pub use migrator::{MIGRATOR, MigrationUrlError, ensure_direct_url};
pub use pool::{MAX_STATEMENT_TIMEOUT, MIN_STATEMENT_TIMEOUT, PostgresSettings, connect_lazy};
pub use unit_of_work::UnitOfWork;
