//! A limiter and the key of the bucket it consumes from.

use std::net::{IpAddr, Ipv6Addr};

use crate::http::guards::is_uuid;

/// The address a bucket is for.
///
/// An IPv4-mapped address is its IPv4 address, and an IPv6 address is its `/64` prefix, the
/// smallest network that one subscriber holds. Text that is no address is kept as it is.
#[must_use]
pub fn bucket_address(text: &str) -> String {
    match text.parse::<IpAddr>().map(|address| address.to_canonical()) {
        Ok(IpAddr::V6(address)) => {
            let prefix = Ipv6Addr::from_bits(address.to_bits() & (u128::MAX << 64));
            format!("{prefix}/64")
        }
        Ok(address) => address.to_string(),
        Err(_error) => text.to_owned(),
    }
}

/// One token to take: from the bucket of `key` of the limiter `limiter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The name of the limiter.
    pub limiter: &'static str,
    /// What the bucket is for: `ip:<address>`, `user:<id>`, `email:<address>` or `client:<id>`.
    pub key: String,
}

impl Target {
    /// The limiter `limiter` for the client address `ip`.
    #[must_use]
    pub fn ip(limiter: &'static str, ip: &str) -> Self {
        Self::of(limiter, "ip", &bucket_address(ip))
    }

    /// The limiter `limiter` for the signed-in `subject`; without a subject the limiter still
    /// applies, keyed by the client address `ip`, so an unresolved caller is never skipped.
    #[must_use]
    pub fn subject_or_ip(limiter: &'static str, subject: Option<&str>, ip: &str) -> Self {
        subject.map_or_else(
            || Self::ip(limiter, ip),
            |subject| Self::user(limiter, subject),
        )
    }

    /// The limiter `limiter` for the user `id` as the route names it: a UUID in any letter case
    /// is one user, so it keys as its lower-case spelling; any other text keys as it is.
    #[must_use]
    pub fn user_path(limiter: &'static str, id: &str) -> Self {
        if is_uuid(id) {
            Self::user(limiter, &id.to_ascii_lowercase())
        } else {
            Self::user(limiter, id)
        }
    }

    /// The limiter `limiter` for the user `id`.
    #[must_use]
    pub fn user(limiter: &'static str, id: &str) -> Self {
        Self::of(limiter, "user", id)
    }

    /// The limiter `limiter` for the e-mail address `email`, already lower-cased.
    #[must_use]
    pub fn email(limiter: &'static str, email: &str) -> Self {
        Self::of(limiter, "email", email)
    }

    /// The limiter `limiter` for the OAuth client `id`.
    #[must_use]
    pub fn client(limiter: &'static str, id: &str) -> Self {
        Self::of(limiter, "client", id)
    }

    fn of(limiter: &'static str, kind: &str, value: &str) -> Self {
        Self {
            limiter,
            key: format!("{kind}:{value}"),
        }
    }
}

#[cfg(test)]
mod tests;
