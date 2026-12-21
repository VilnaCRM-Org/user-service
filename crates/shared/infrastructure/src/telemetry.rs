//! Telemetry adapters: the Prometheus registry, the JSON log format with its scrubber and the
//! audit channel.

pub mod audit;
pub mod log;
pub mod prometheus;
pub mod scrub;

pub use audit::{AUDIT_TARGET, TracingAuditLog};
pub use log::JsonLines;
pub use prometheus::PrometheusMetrics;
