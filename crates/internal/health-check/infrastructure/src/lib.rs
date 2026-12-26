//! Health-check context, infrastructure layer: the probes that check PostgreSQL, Valkey and the
//! mounted key files and implement the `HealthProbe` port of the domain crate.
//!
//! This crate never names an application crate: the probes are wired in by the composition root.

pub mod probe;

pub use probe::key_material::KeyMaterialProbe;
pub use probe::postgres::PostgresProbe;
pub use probe::valkey::ValkeyProbe;
