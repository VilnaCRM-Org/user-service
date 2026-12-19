//! Bounded context `oauth`, domain layer: aggregates, value objects, domain events, domain
//! errors and the ports (such as repository traits) that the infrastructure layer implements.
//!
//! This crate is framework-free. It depends on domain crates only: its own context and the shared
//! kernel, never another bounded context.
//!
//! The model is that of the OAuth 2 server of the PHP service: clients, the three grants that stay
//! enabled, the two scopes, and the access tokens, authorization codes and refresh tokens.

pub mod client;
pub mod code;
pub mod grant;
pub mod pkce;
pub mod repository;
pub mod scope;
pub mod secret;
pub mod token;
