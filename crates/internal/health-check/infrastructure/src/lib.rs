//! Health-check context, infrastructure layer: the probes that check PostgreSQL and the cache and
//! implement the `HealthProbe` port of the domain crate.
//!
//! This crate never names an application crate: the probes are wired in by the composition root.

pub mod probe;

pub use probe::cache::CacheProbe;
pub use probe::kafka::KafkaProbe;
pub use probe::postgres::PostgresProbe;
