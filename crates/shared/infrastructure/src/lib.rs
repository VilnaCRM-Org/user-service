//! Shared kernel, infrastructure layer: the in-process bus implementations and the adapters of the
//! technical ports (cache, clock, UUID generator, message broker), plus the PostgreSQL pool factory with the
//! embedded migrations.
//!
//! Every port implemented here lives in a domain crate; this crate never names an application crate.

pub mod bus;
pub mod cache;
pub mod clock;
pub mod fallback;
pub mod flags;
pub mod heartbeat;
pub mod i18n;
pub mod id;
pub mod kafka;
pub mod mail;
pub mod persistence;
pub mod rate_limit;
pub mod storage;
pub mod telemetry;
pub mod valkey;
