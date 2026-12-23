//! Bounded context `user`, application layer: commands, queries and their handlers, event
//! subscribers, application errors and the API-facing adapters (`http` and `graphql`).
//!
//! This crate depends on the domain layer of its own context and of the shared kernel, never on the
//! infrastructure layer. The use-case modules (`command`, `query`, `subscriber`, `error`) do not
//! import `axum`, `utoipa` or `async_graphql`; only `http`, `graphql` and `problem` may.

mod audit;
pub mod command;
pub mod credential_reset;
pub mod deletion;
pub mod error;
pub mod graphql;
pub mod http;
pub mod problem;
pub mod query;
pub mod session_guard;
pub mod step_up;
pub mod subscriber;

#[cfg(test)]
mod testing;

#[cfg(test)]
mod registration_testing;

#[cfg(test)]
mod debug_tests;
