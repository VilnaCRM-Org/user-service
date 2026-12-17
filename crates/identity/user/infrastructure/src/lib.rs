//! Bounded context `user`, infrastructure layer: the adapters that implement the ports of the
//! domain layer, such as persistence, cache and messaging.
//!
//! This crate depends on the domain layer of its own context and of the shared kernel, never on the
//! application layer. SQL lives here and nowhere else.

pub mod avatar;
pub mod cache;
pub mod crypto;
pub mod jwt;
pub mod lockout;
pub mod password_reset_limiter;
pub mod persistence;
pub mod social;
pub mod totp;
pub mod webauthn;
