//! Key-value ports and the fail mode of their callers.
//!
//! The port itself lives in the shared domain crate so that the in-memory fake of `test-support`
//! can implement it; this module re-exports it and adds the rule every caller states: what a failure
//! of the store means for it.

pub use shared_domain::port::kv::{KeyValueError, KeyValueStore, Window};

/// What a caller does when the store is unavailable (section 4 of the architecture).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailMode {
    /// The caller cannot decide without the store (lockout, limits, social state): the error
    /// reaches the client as 503 with `Retry-After`.
    Closed,
    /// The caller can do without the store (the read cache): the failure is a miss and a warning.
    Open,
}

impl FailMode {
    /// Settles the `result` of an operation on the key family `family`.
    ///
    /// A success passes through. A failure stays an error when the mode is [`FailMode::Closed`]; when
    /// it is [`FailMode::Open`] it is logged as a warning and `miss` is returned.
    ///
    /// # Errors
    ///
    /// The [`KeyValueError`] of `result`, in closed mode.
    pub fn settle<T>(
        self,
        family: &str,
        result: Result<T, KeyValueError>,
        miss: T,
    ) -> Result<T, KeyValueError> {
        result.or_else(|error| self.recover(family, error).map(|()| miss))
    }

    fn recover(self, family: &str, error: KeyValueError) -> Result<(), KeyValueError> {
        match self {
            Self::Closed => Err(error),
            Self::Open => {
                warn_miss(family, &error);
                Ok(())
            }
        }
    }
}

fn warn_miss(family: &str, error: &KeyValueError) {
    tracing::warn!(key_family = family, %error, "key-value store down, treated as a miss");
}

#[cfg(test)]
mod tests;
