//! The in-app rate limiters: the 29 limiters of the PHP service, the endpoints and GraphQL
//! mutations that each of them counts, and the token-bucket engine behind them.
//!
//! [`RateLimitGate::check`] is the whole decision for one request: it takes the tokens of the
//! limiters of the endpoint, then those that need a lookup, then the global limiter of the
//! caller, and stops at the first bucket that is empty.

pub mod bucket;
pub mod catalogue;
#[cfg(test)]
mod coverage;
pub mod engine;
pub mod graphql;
pub mod memory;
pub mod payload;
pub mod request;
pub mod rest;
pub mod target;
pub mod text;

pub use engine::{MissingLimit, RateLimitGate, RateLimiter, Verdict};
pub use memory::InMemoryBuckets;
pub use request::{
    BearerIdentity, Callers, NoIdentity, NoPendingSessions, PendingSessions, RequestFacts,
};
pub use target::Target;
