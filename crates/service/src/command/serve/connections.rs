//! The cap on the open connections of a listener (OWASP API4:2023).
//!
//! At the cap the listener stops accepting until a connection closes. Nothing is reset and nothing
//! queues in the process: a new client waits in the accept backlog of the kernel.

use std::sync::{Arc, Mutex, PoisonError};

use shared_domain::{Gauge, Metrics};
use shared_infrastructure::telemetry::PrometheusMetrics;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::config::Config;

/// At most `max` connections at once, counted in the open-connections gauge.
#[derive(Debug, Clone)]
pub(crate) struct ConnectionLimit {
    places: Arc<Semaphore>,
    open: Arc<Mutex<u32>>,
    metrics: Arc<dyn Metrics>,
}

/// The place of one open connection, given back when it is dropped.
#[derive(Debug)]
pub(crate) struct OpenConnection {
    limit: ConnectionLimit,
    _place: OwnedSemaphorePermit,
}

impl ConnectionLimit {
    pub(crate) fn new(max: u32, metrics: Arc<dyn Metrics>) -> Self {
        let max = usize::try_from(max).unwrap_or(usize::MAX);
        Self {
            places: Arc::new(Semaphore::new(max.min(Semaphore::MAX_PERMITS))),
            open: Arc::default(),
            metrics,
        }
    }

    /// The cap of the API listener.
    pub(crate) fn of_api(config: &Config, metrics: &Arc<PrometheusMetrics>) -> Self {
        let metrics = Arc::<PrometheusMetrics>::clone(metrics);
        Self::new(config.limits.http_max_connections, metrics)
    }

    /// Waits for a free place; `None` only if the semaphore were closed, which nothing does.
    pub(crate) async fn place(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.places).acquire_owned().await.ok()
    }

    /// Counts the connection that was accepted into `place`.
    pub(crate) fn opened(&self, place: OwnedSemaphorePermit) -> OpenConnection {
        self.count(|open| open.saturating_add(1));
        OpenConnection {
            limit: self.clone(),
            _place: place,
        }
    }

    /// Changes the count and the gauge under one lock, so that the gauge cannot keep a stale value.
    fn count(&self, change: impl FnOnce(u32) -> u32) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        *open = change(*open);
        self.metrics
            .set(Gauge::HttpOpenConnections, f64::from(*open));
    }
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        self.limit.count(|open| open.saturating_sub(1));
    }
}

#[cfg(test)]
mod tests;
