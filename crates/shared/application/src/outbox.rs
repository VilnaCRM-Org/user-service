//! The transactional outbox: the envelopes of the events of the service and the relay that
//! publishes them.
//!
//! An event is written to the outbox in the transaction of the change that raised it
//! (`shared_infrastructure::persistence::outbox::append`), and the relay publishes the rows to
//! the broker at least once. Ports live in `shared_domain::port::{messaging, outbox}`.

pub mod envelope;
pub mod relay;

pub use envelope::{EnvelopeError, notification_message, user_event_message};
pub use relay::{
    BROKER_REASON, CountingRelayMetrics, LEASE_LOST_REASON, OutboxRelay, PUBLISH_FAILURES_METRIC,
    REJECTED_REASON, RegistryRelayMetrics, RelayMetrics, RelayPorts, RelaySettings,
    SETTLE_FAILED_REASON,
};
