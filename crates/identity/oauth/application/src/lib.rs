//! Bounded context `oauth`, application layer: commands, queries and their handlers, event
//! subscribers, application errors and the API-facing adapter (`http`).
//!
//! This crate depends on the domain layer of its own context and of the shared kernel, never on the
//! infrastructure layer. The use-case modules (`token_endpoint`, `grant`) do not import `axum` or
//! `utoipa`; only `http` may. The OAuth server has no GraphQL surface.

pub mod authorize_endpoint;
pub mod grant;
pub mod http;
pub mod revocation;
pub mod token_endpoint;

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
pub(crate) mod fakes_authorization;
