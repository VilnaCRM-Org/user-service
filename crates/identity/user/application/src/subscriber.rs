//! The subscribers of `user.events.v1`: handlers that the consumer (`service consume`) calls once
//! per `(event_id, event_type)`.
//!
//! The log of the processed messages makes a second delivery a no-op, and a handler that fails is
//! retried, so every handler here gives the same result when it runs again for the same message.

pub mod account_notifications;
pub mod avatar_cleanup;
pub mod mail_records_cleanup;
pub mod metrics;

#[cfg(test)]
mod testing;
