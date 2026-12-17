//! Ports of the gauges that are read, not counted: the database pool and the backlogs of the
//! outbox and of the mail deliveries.

use std::time::Duration;

/// How full a connection pool is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolUsage {
    /// Most connections the pool opens.
    pub max: u32,
    /// Connections the pool holds open, idle or not.
    pub open: u32,
    /// Open connections that nobody uses.
    pub idle: u32,
}

impl PoolUsage {
    /// Open connections that a query uses.
    #[must_use]
    pub const fn in_use(self) -> u32 {
        self.open.saturating_sub(self.idle)
    }
}

/// Reads how full the pool is; it never touches the database.
pub trait PoolProbe: std::fmt::Debug + Send + Sync {
    /// The usage now.
    fn usage(&self) -> PoolUsage;
}

/// What waits in the outbox and in the mail deliveries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlog {
    /// Outbox messages not yet published.
    pub outbox_pending: u64,
    /// Age of the oldest of them; zero when none waits.
    pub outbox_oldest_age: Duration,
    /// Mail deliveries waiting to be sent.
    pub mail_pending: u64,
    /// Failed mail deliveries.
    pub mail_failed: u64,
}

/// The backlog could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the backlog of the outbox and of the mail deliveries could not be read")]
pub struct BacklogUnavailable;

/// Reads the backlogs with a few cheap queries.
#[async_trait::async_trait]
pub trait BacklogProbe: std::fmt::Debug + Send + Sync {
    /// The backlogs now.
    ///
    /// # Errors
    ///
    /// [`BacklogUnavailable`] when the database cannot answer.
    async fn backlog(&self) -> Result<Backlog, BacklogUnavailable>;
}

#[cfg(test)]
mod tests;
