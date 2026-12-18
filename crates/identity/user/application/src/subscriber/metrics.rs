//! The business metrics of the events, and the count of the subscribers that fail.
//!
//! PHP emitted `UsersRegistered`, `UsersUpdated` and `PasswordResetRequests` from three
//! subscribers of the same names; the counters of the catalogue are those metrics. A failure of any
//! subscriber grows `user_service_event_subscriber_failures_total{subscriber}` and is handed back to
//! the consumer, which retries or parks the message. The request that produced the event finished
//! long before, so it is never affected.

use std::sync::Arc;

use shared_application::consumer::{ConsumedMessage, HandlerError, MessageHandler};
use shared_domain::{Counter, Label, Metrics};
use user_domain::password_reset::PasswordResetRequested;
use user_domain::user::{EmailChanged, PasswordChanged, UserRegistered};

/// The name of the subscriber in the failure metric.
pub const SUBSCRIBER: &str = "business_metrics";

/// The counter that each event type grows, as PHP's metrics subscribers did.
pub const COUNTED: [(&str, Counter); 4] = [
    (UserRegistered::EVENT_TYPE, Counter::UsersRegistered),
    (EmailChanged::EVENT_TYPE, Counter::UsersUpdated),
    (PasswordChanged::EVENT_TYPE, Counter::UsersUpdated),
    (
        PasswordResetRequested::EVENT_TYPE,
        Counter::PasswordResetRequests,
    ),
];

/// Adds one to a counter of the catalogue.
#[derive(Debug, Clone)]
pub struct BusinessMetric {
    metrics: Arc<dyn Metrics>,
    counter: Counter,
}

impl BusinessMetric {
    /// The subscriber that grows `counter` in `metrics`.
    #[must_use]
    pub fn new(metrics: Arc<dyn Metrics>, counter: Counter) -> Self {
        Self { metrics, counter }
    }
}

#[async_trait::async_trait]
impl MessageHandler for BusinessMetric {
    async fn handle(&self, _message: &ConsumedMessage) -> Result<(), HandlerError> {
        self.metrics.increment(self.counter, &[]);
        Ok(())
    }
}

/// Counts the failures of the subscriber it wraps, under the label `subscriber`.
#[derive(Debug, Clone)]
pub struct FailureCounted {
    subscriber: &'static str,
    inner: Arc<dyn MessageHandler>,
    metrics: Arc<dyn Metrics>,
}

impl FailureCounted {
    /// `inner`, counted in `metrics` as `subscriber` when it fails.
    #[must_use]
    pub fn new(
        subscriber: &'static str,
        inner: Arc<dyn MessageHandler>,
        metrics: Arc<dyn Metrics>,
    ) -> Self {
        Self {
            subscriber,
            inner,
            metrics,
        }
    }
}

#[async_trait::async_trait]
impl MessageHandler for FailureCounted {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        let outcome = self.inner.handle(message).await;
        if let Err(error) = &outcome {
            self.metrics.increment(
                Counter::EventSubscriberFailures,
                &[(Label::Subscriber, self.subscriber)],
            );
            tracing::warn!(
                subscriber = self.subscriber,
                event_type = %message.key.event_type,
                class = error.class(),
                "an event subscriber failed"
            );
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
