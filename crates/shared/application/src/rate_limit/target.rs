//! A limiter and the key of the bucket it consumes from.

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
        Self::of(limiter, "ip", ip)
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
