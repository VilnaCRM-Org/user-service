use std::collections::BTreeSet;

use super::{Counter, Gauge, Histogram, Label, Metrics as _, NoMetrics};

fn names() -> Vec<&'static str> {
    Counter::ALL
        .iter()
        .map(|counter| counter.name())
        .chain(Gauge::ALL.iter().map(|gauge| gauge.name()))
        .chain(Histogram::ALL.iter().map(|histogram| histogram.name()))
        .collect()
}

#[test]
fn every_metric_has_its_own_name() {
    let unique: BTreeSet<&str> = names().into_iter().collect();
    assert_eq!(unique.len(), names().len());
    assert!(Counter::ALL.iter().all(|c| c.name().ends_with("_total")));
    assert!(Gauge::ALL.iter().all(|g| !g.name().ends_with("_total")));
}

#[test]
fn every_metric_has_a_help_text() {
    let helps = Counter::ALL
        .iter()
        .map(|counter| counter.help())
        .chain(Gauge::ALL.iter().map(|gauge| gauge.help()))
        .chain(Histogram::ALL.iter().map(|histogram| histogram.help()));
    for help in helps {
        assert!(help.ends_with('.'), "{help}");
    }
}

#[test]
fn the_names_follow_the_platform_contract() {
    assert_eq!(
        Histogram::HttpRequestDuration.name(),
        "http_server_request_duration_seconds"
    );
    assert_eq!(
        Gauge::HttpActiveRequests.name(),
        "http_server_active_requests"
    );
    for name in names() {
        assert!(
            ["http_server_", "outbox_", "consumer_"]
                .iter()
                .any(|prefix| name.starts_with(prefix)),
            "{name}"
        );
    }
}

#[test]
fn the_http_series_carry_the_platform_labels() {
    let route_labels: Vec<&str> = Histogram::HttpRequestDuration
        .labels()
        .iter()
        .map(|label| label.name())
        .collect();
    assert_eq!(
        route_labels,
        [
            "http_request_method",
            "http_route",
            "http_response_status_code"
        ]
    );
    assert_eq!(Gauge::HttpActiveRequests.labels(), [Label::Method]);
}

#[test]
fn the_other_series_carry_only_their_own_labels() {
    assert_eq!(Counter::OutboxPublishFailures.labels(), [Label::Reason]);
    assert_eq!(Counter::ConsumerMessagesConsumed.labels(), [Label::Topic]);
    assert_eq!(Counter::ConsumerMessagesFailed.labels(), [Label::Topic]);
    assert!(
        Gauge::ALL[1..]
            .iter()
            .all(|gauge| gauge.labels().is_empty())
    );
    assert_eq!(Label::Reason.name(), "reason");
    assert_eq!(Label::Topic.name(), "topic");
}

#[test]
fn the_buckets_ascend() {
    assert!(Histogram::BUCKETS.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn the_default_recorder_accepts_everything() {
    let metrics = NoMetrics;
    metrics.increment(Counter::OutboxPublishFailures, &[]);
    metrics.set(Gauge::OutboxPending, 1.0);
    metrics.add(Gauge::HttpActiveRequests, &[], 1.0);
    metrics.observe(Histogram::HttpRequestDuration, &[], 1.0);
}
