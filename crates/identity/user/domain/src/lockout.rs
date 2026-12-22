//! The lockout of an account after repeated failed sign-ins.
//!
//! The PHP rule: every failed sign-in of an e-mail address counts inside a window; the attempt that
//! reaches the limit locks the account for a fixed time. While the lock stands, failures are not
//! counted and not even a correct password is accepted. A successful sign-in forgets the count.
//! The counters live in a key-value store that expires keys; an unreachable store refuses the
//! sign-in (it fails closed).
//!
//! The PHP rule let anybody lock any account for everyone, so the count has two scopes (security
//! finding SEC-23). The failures of one account from one client network (the IPv4 /24 or the IPv6
//! /64 of the client address) lock that account for that network at [`MAX_ATTEMPTS`]; the failures
//! of the account from every network together lock it for everyone at the much higher
//! [`MAX_ACCOUNT_ATTEMPTS`], which keeps a distributed guesser bounded. A correct password from a
//! network that is not locked signs in unless the account-wide lock stands.

use std::net::IpAddr;
use std::time::Duration;

use shared_domain::{Classified, ErrorClass};

pub mod second_factor;

/// The PHP limit of failed sign-ins that locks the account for the network of the client.
pub const MAX_ATTEMPTS: u32 = 20;

/// The limit of failed sign-ins of one account, from every network together, that locks the
/// account for everyone.
pub const MAX_ACCOUNT_ATTEMPTS: u32 = 100;

/// The PHP window in which failed sign-ins count.
pub const ATTEMPT_WINDOW: Duration = Duration::from_hours(1);

/// The PHP time an account stays locked.
pub const LOCK_DURATION: Duration = Duration::from_mins(15);

/// The numbers of the lockout rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockoutPolicy {
    /// How many failures of one client network inside the window lock the account for it.
    pub max_attempts: u32,
    /// How many failures from every network together inside the window lock the account for
    /// everyone.
    pub account_max_attempts: u32,
    /// How long a failure counts; the first failure starts the window and later ones never extend it.
    pub attempt_window: Duration,
    /// How long a locked account stays locked; the lock is never extended.
    pub lock_duration: Duration,
}

impl Default for LockoutPolicy {
    fn default() -> Self {
        Self {
            max_attempts: MAX_ATTEMPTS,
            account_max_attempts: MAX_ACCOUNT_ATTEMPTS,
            attempt_window: ATTEMPT_WINDOW,
            lock_duration: LOCK_DURATION,
        }
    }
}

/// The store of the counters could not answer, so the sign-in cannot be decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the lockout store is unavailable; retry after {retry_after:?}")]
pub struct LockoutStoreError {
    /// How long a client should wait before it tries again (the `Retry-After` hint).
    pub retry_after: Duration,
}

impl Classified for LockoutStoreError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Transient
    }
}

/// The text that stands for a client address that is not an IP address; all of them share it.
pub const UNKNOWN_NETWORK: &str = "unknown";

/// The client network of `address`: its IPv4 /24 (`203.0.113.0/24`) or its IPv6 /64
/// (`2001:db8:1:2::/64`); an IPv4 address in the IPv6 form counts as IPv4. A text that is not an IP
/// address is [`UNKNOWN_NETWORK`].
#[must_use]
pub fn client_network(address: &str) -> String {
    match address.trim().parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4_network(v4),
        Ok(IpAddr::V6(v6)) => v6.to_ipv4_mapped().map_or_else(
            || {
                let [first, second, third, fourth, ..] = v6.segments();
                let prefix = std::net::Ipv6Addr::new(first, second, third, fourth, 0, 0, 0, 0);
                format!("{prefix}/64")
            },
            v4_network,
        ),
        Err(_) => UNKNOWN_NETWORK.to_owned(),
    }
}

fn v4_network(address: std::net::Ipv4Addr) -> String {
    let [first, second, third, _host] = address.octets();
    format!("{first}.{second}.{third}.0/24")
}

/// Counts the failed sign-ins of an account and holds its locks.
///
/// `email` is always the normalised address (trimmed, lower case), so every spelling of an address
/// shares one counter. `client_address` is the address of the client as the service read it; the
/// store reduces it to its [`client_network`].
#[async_trait::async_trait]
pub trait LockoutStore: std::fmt::Debug + Send + Sync {
    /// The numbers this store applies.
    fn policy(&self) -> LockoutPolicy;

    /// Whether the account of `email` is locked for everyone, or for the network of
    /// `client_address`.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn is_locked(&self, email: &str, client_address: &str)
    -> Result<bool, LockoutStoreError>;

    /// How much longer the account of `email` stays locked for the client at `client_address`:
    /// the longer of its two locks, zero when neither stands.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn lock_remaining(
        &self,
        email: &str,
        client_address: &str,
    ) -> Result<Duration, LockoutStoreError>;

    /// Counts one failed sign-in, for the network of `client_address` and for the account, and
    /// answers whether the account is locked for this client now.
    ///
    /// While a lock stands the failure it covers is not counted. The failure that reaches a limit
    /// sets that lock once and restarts that count.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn record_failure(
        &self,
        email: &str,
        client_address: &str,
    ) -> Result<bool, LockoutStoreError>;

    /// Forgets the failures of `email` from the network of `client_address`, after a correct
    /// password. The count of the whole account lives out its window, so that a correct password
    /// does not wipe what a guesser made.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn clear(&self, email: &str, client_address: &str) -> Result<(), LockoutStoreError>;

    /// Forgets the counts and the locks of the account, of the whole account and of every client
    /// network, after a password reset.
    ///
    /// # Errors
    ///
    /// [`LockoutStoreError`] when the store cannot answer.
    async fn clear_account(&self, email: &str) -> Result<(), LockoutStoreError>;
}

#[cfg(test)]
mod tests;
