//! Bounded context `user`, domain layer: aggregates, value objects, domain events, domain
//! errors and the ports (such as repository traits) that the infrastructure layer implements.
//!
//! This crate is framework-free. It depends on domain crates only: its own context and the shared
//! kernel, never another bounded context.

pub mod access_token;
pub mod avatar;
pub mod confirmation;
pub mod credential;
pub mod deletion;
pub mod email_change;
pub mod lockout;
pub mod mail_records;
pub mod notification;
pub mod passkey;
pub mod password_reset;
pub mod profile;
pub mod session;
pub mod social;
pub mod two_factor;
pub mod user;
