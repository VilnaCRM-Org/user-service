//! The transactional outbox: the envelope of the events of the service and the relay that
//! publishes the stored ones.
//!
//! An event is written to the outbox in the transaction of the change that raised it, and the relay
//! publishes the rows to the broker at least once. Ports live in
//! `shared_domain::port::{messaging, outbox}`.

pub mod envelope;
pub mod relay;

pub use envelope::{EnvelopeError, event_message};
pub use relay::{OutboxRelay, RelayPorts, RelaySettings};
