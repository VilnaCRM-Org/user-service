//! What the service last saw of the brokers, and the task that keeps it fresh.
//!
//! The readiness probe reads [`BrokerState`] and never calls the brokers, so a probe that is
//! asked many times a second, or while the brokers are down, costs them nothing.

use async_trait::async_trait;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use shared_domain::port::messaging::{BrokerHealth, MessagingError};
use tokio::time::Instant;

use super::{KafkaSettings, KrafkaMetadata};

/// The time of the last answer of the brokers.
#[derive(Debug)]
pub struct BrokerState {
    window: Duration,
    answered_at: Mutex<Option<Instant>>,
}

impl BrokerState {
    /// The state of a service that has not heard from the brokers yet; an answer stands for
    /// `window`.
    #[must_use]
    pub const fn new(window: Duration) -> Self {
        Self {
            window,
            answered_at: Mutex::new(None),
        }
    }

    /// Notes that the brokers answered now.
    pub fn succeeded(&self) {
        *self
            .answered_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    fn is_fresh(&self) -> bool {
        self.answered_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|at| at.elapsed() < self.window)
    }
}

impl BrokerHealth for BrokerState {
    fn check(&self) -> Result<(), MessagingError> {
        if self.is_fresh() {
            Ok(())
        } else {
            Err(MessagingError::Unavailable)
        }
    }
}

/// What the monitor asks. Behind a trait object, so that the client's handles stay out of the
/// type of the monitor and of everything that owns one.
#[async_trait]
trait Cluster: std::fmt::Debug + Send + Sync {
    async fn answers(&self) -> bool;
}

#[async_trait]
impl Cluster for KrafkaMetadata {
    async fn answers(&self) -> bool {
        self.fetch().await.is_ok()
    }
}

/// Asks the brokers for their metadata a few times within each window.
#[derive(Debug)]
pub struct BrokerMonitor {
    metadata: Box<dyn Cluster>,
    state: Arc<BrokerState>,
}

impl BrokerMonitor {
    /// The monitor of the brokers of `settings` that notes its answers in `state`.
    #[must_use]
    pub fn new(settings: KafkaSettings, state: Arc<BrokerState>) -> Self {
        Self::over(KrafkaMetadata::new(settings), state)
    }

    /// The monitor over an existing metadata check.
    #[must_use]
    pub fn over(metadata: KrafkaMetadata, state: Arc<BrokerState>) -> Self {
        Self {
            metadata: Box::new(metadata),
            state,
        }
    }

    /// One metadata request; an answer is noted, a failure is only logged by the request.
    pub async fn refresh(&self) {
        if self.metadata.answers().await {
            self.state.succeeded();
        }
    }

    /// Refreshes at once and then three times a window until `stop` completes.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) {
        let mut stop = std::pin::pin!(stop);
        let third = self.state.window.checked_div(3).unwrap_or_default();
        let pause = third.max(Duration::from_millis(1));
        loop {
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = self.refresh() => {}
            }
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = tokio::time::sleep(pause) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
