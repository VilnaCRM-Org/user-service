use super::{Counter, Gauge, Histogram, Label, Metrics as _, NoMetrics};

#[test]
fn every_metric_name_is_unique_and_prefixed() {
    let mut names: Vec<&str> = Counter::ALL.iter().map(|counter| counter.name()).collect();
    names.extend(Gauge::ALL.iter().map(|gauge| gauge.name()));
    names.extend(Histogram::ALL.iter().map(|histogram| histogram.name()));
    let count = names.len();
    names.sort_unstable();
    names.dedup();

    assert_eq!(names.len(), count);
    assert!(names.iter().all(|name| name.starts_with("user_service_")));
}

#[test]
fn counters_end_in_total_and_gauges_do_not() {
    assert!(
        Counter::ALL
            .iter()
            .all(|counter| counter.name().ends_with("_total"))
    );
    assert!(
        Gauge::ALL
            .iter()
            .all(|gauge| !gauge.name().ends_with("_total"))
    );
}

#[test]
fn every_metric_has_a_help_text() {
    assert!(
        Counter::ALL
            .iter()
            .all(|counter| counter.help().ends_with('.'))
    );
    assert!(Gauge::ALL.iter().all(|gauge| gauge.help().ends_with('.')));
    assert!(
        Histogram::ALL
            .iter()
            .all(|histogram| histogram.help().ends_with('.'))
    );
}

#[test]
fn labels_are_the_declared_ones() {
    assert_eq!(
        Counter::EndpointInvocations.labels(),
        [Label::Endpoint, Label::Operation]
    );
    assert_eq!(
        Counter::EndpointOperations.labels(),
        [Label::Endpoint, Label::Operation, Label::Status]
    );
    assert_eq!(
        Counter::EventSubscriberFailures.labels(),
        [Label::Subscriber]
    );
    assert_eq!(Counter::OutboxPublishFailures.labels(), [Label::Reason]);
    assert_eq!(Counter::UsersRegistered.labels(), []);
    assert_eq!(Counter::UsersUpdated.labels(), []);
    assert_eq!(Counter::PasswordResetRequests.labels(), []);
    assert_eq!(Counter::ClientAddressFallbacks.labels(), []);
    assert_eq!(Counter::AccountLockouts.labels(), []);
    assert_eq!(Counter::RateLimitRejections.labels(), [Label::Limiter]);
    assert_eq!(Counter::RateLimitStoreFailures.labels(), []);
    assert_eq!(
        Counter::ValkeyCallFailures.labels(),
        [Label::Stage, Label::Reason]
    );
    assert_eq!(Histogram::ValkeyCallDuration.labels(), [Label::Stage]);
    assert_eq!(Counter::ValkeyBreakerOpened.labels(), []);
    assert_eq!(
        Counter::StoreFallback.labels(),
        [Label::Use, Label::Outcome]
    );
    assert_eq!(Histogram::StoreFallbackDuration.labels(), []);
    assert_eq!(Counter::ConsumerMessagesConsumed.labels(), [Label::Topic]);
    assert_eq!(Counter::ConsumerMessagesFailed.labels(), [Label::Topic]);
    assert_eq!(
        Histogram::HttpRequestDuration.labels(),
        [Label::Endpoint, Label::Operation, Label::Status]
    );
}

#[test]
fn histogram_buckets_ascend() {
    assert!(Histogram::BUCKETS.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn label_names_are_lower_case_words() {
    let names: Vec<_> = [
        Label::Endpoint,
        Label::Operation,
        Label::Status,
        Label::Subscriber,
        Label::Reason,
        Label::Topic,
        Label::Limiter,
        Label::Stage,
        Label::Use,
        Label::Outcome,
    ]
    .iter()
    .map(|label| label.name())
    .collect();

    assert_eq!(
        names,
        [
            "endpoint",
            "operation",
            "status",
            "subscriber",
            "reason",
            "topic",
            "limiter",
            "stage",
            "use",
            "outcome"
        ]
    );
}

#[test]
fn the_null_recorder_accepts_everything() {
    let metrics = NoMetrics;

    metrics.increment(Counter::UsersRegistered, &[]);
    metrics.set(Gauge::OutboxPending, 1.0);
    metrics.observe(Histogram::HttpRequestDuration, &[], 0.1);
}
