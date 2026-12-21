use std::sync::Arc;

use serde_json::json;
use shared_application::consumer::{HandlerError, MessageHandler as _};
use shared_domain::{Counter, Gauge, Histogram, Label, Metrics as _};

use super::{BusinessMetric, COUNTED, FailureCounted};
use crate::subscriber::testing::{SeenMetrics, message};

#[derive(Debug)]
struct Outcome(Result<(), HandlerError>);

#[async_trait::async_trait]
impl shared_application::consumer::MessageHandler for Outcome {
    async fn handle(
        &self,
        _message: &shared_application::consumer::ConsumedMessage,
    ) -> Result<(), HandlerError> {
        self.0.clone()
    }
}

#[test]
fn the_events_grow_the_counters_that_php_grew() {
    assert_eq!(
        COUNTED,
        [
            ("user.registered", Counter::UsersRegistered),
            ("email.changed", Counter::UsersUpdated),
            ("password.changed", Counter::UsersUpdated),
            (
                "user.password_reset_requested",
                Counter::PasswordResetRequests
            ),
        ]
    );
}

#[tokio::test]
async fn the_metric_grows_by_one_per_message() {
    let metrics = Arc::new(SeenMetrics::default());
    let subscriber = BusinessMetric::new(
        Arc::<SeenMetrics>::clone(&metrics),
        Counter::UsersRegistered,
    );

    subscriber
        .handle(&message("user.registered", &json!({})))
        .await
        .unwrap();

    assert_eq!(metrics.count(Counter::UsersRegistered), 1);
    assert_eq!(metrics.labels(Counter::UsersRegistered), vec![vec![]]);
}

#[tokio::test]
async fn a_subscriber_that_works_is_not_counted_as_failed() {
    let metrics = Arc::new(SeenMetrics::default());
    let counted = FailureCounted::new(
        "avatar_cleanup",
        Arc::new(Outcome(Ok(()))),
        Arc::<SeenMetrics>::clone(&metrics),
    );

    counted
        .handle(&message("user.deleted", &json!({})))
        .await
        .unwrap();

    assert_eq!(metrics.count(Counter::EventSubscriberFailures), 0);
}

#[tokio::test]
async fn a_failure_grows_the_counter_of_its_subscriber_and_is_handed_back() {
    let metrics = Arc::new(SeenMetrics::default());
    let failure = HandlerError::Transient("down".to_owned());
    let counted = FailureCounted::new(
        "avatar_cleanup",
        Arc::new(Outcome(Err(failure.clone()))),
        Arc::<SeenMetrics>::clone(&metrics),
    );

    let outcome = counted.handle(&message("user.deleted", &json!({}))).await;

    assert_eq!(outcome, Err(failure));
    assert_eq!(
        metrics.labels(Counter::EventSubscriberFailures),
        vec![vec![(Label::Subscriber, "avatar_cleanup".to_owned())]]
    );
}

#[test]
fn the_double_counts_increments_only() {
    let metrics = SeenMetrics::default();

    metrics.set(Gauge::OutboxPending, 1.0);
    metrics.observe(Histogram::HttpRequestDuration, &[], 1.0);
    metrics.increment(Counter::UsersRegistered, &[]);

    assert_eq!(metrics.count(Counter::UsersRegistered), 1);
}
