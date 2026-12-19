//! Clock port.

/// Source of the current time.
///
/// Production code reads the time only through this port, so a test advances a fake clock and
/// every component sees the new time.
pub trait Clock: std::fmt::Debug + Send + Sync {
    /// The current time.
    fn now(&self) -> std::time::SystemTime;
}
