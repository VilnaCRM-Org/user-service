//! The database as the standby of Valkey.
//!
//! [`ValkeyGuard`] is the one circuit breaker of the process: every use of Valkey asks it first, so
//! a dead Valkey costs a few slow calls and not one per request. [`FallbackBuckets`] and
//! [`FallbackKeyValue`] put a use that Valkey did not answer to [`PgFallbackStore`];
//! [`GuardedCache`] has no standby and is a miss instead. When the database does not answer either,
//! the use fails, as it did without a standby: the limiters and the lockouts stay closed.
//!
//! The two stores are not copies of each other. What keeps a switch between them safe is written at
//! [`FallbackKeyValue`].

mod buckets;
mod cache;
#[cfg(test)]
mod doubles;
mod guard;
mod key_value;
mod postgres;
mod standby;

pub use buckets::FallbackBuckets;
pub use cache::GuardedCache;
pub use guard::{Refused, ValkeyGuard};
pub use key_value::FallbackKeyValue;
pub use postgres::{MAX_CONNECTIONS, PgFallbackStore, standby_settings};
pub use standby::{StandbyStore, StoreUse, declare_metrics};
