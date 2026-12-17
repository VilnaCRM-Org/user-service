//! Shared kernel, application layer: the problem document, the problem-aware request extractors, the
//! fallbacks, the request-budget middleware and the GraphQL error helpers that every bounded
//! context reuses, and the outbox that carries the events of the service to the broker.
//!
//! Use cases stay transport-free; only the `http` and `graphql` modules may name `axum`, `utoipa`
//! or `async_graphql`.

pub mod consumer;
pub mod flags;
pub mod graphql;
pub mod http;
pub mod i18n;
pub mod kv;
pub mod mail;
pub mod metrics;
pub mod outbox;
pub mod rate_limit;
pub mod storage;
