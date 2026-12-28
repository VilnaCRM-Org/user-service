//! The consumers: decoding of the envelopes, the registry of handlers, the retry policy, the
//! dead-letter records and the loop that applies each event once.
//!
//! Delivery is at least once: a record is read again until its offset is committed, and the log of
//! the processed messages (`shared_domain::port::consumption::ProcessedMessages`) makes the second
//! delivery of an `(event_id, event_type)` a no-op. A handler that fails is retried through
//! `<topic>.retry`, and a message that exhausts its attempts, or that no retry can help, is parked
//! in `<topic>.dlq` for `service redrive`.

pub mod dead_letter;
pub mod handler;
pub mod redrive;
pub mod retry;
pub mod worker;

pub use handler::{
    ConsumedMessage, DecodeError, DuplicateHandler, HandlerError, HandlerRegistry, MessageHandler,
};
pub use redrive::{RedriveEntry, RedriveError, RedriveReport, RedriveRequest, redrive};
pub use retry::{RetryPolicy, Verdict};
pub use worker::{ConsumerError, ConsumerPorts, ConsumerSettings, MessageConsumer};

#[cfg(test)]
mod fakes;
