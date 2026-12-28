use shared_domain::{Counter, Gauge, Histogram, Label};

use super::*;

fn registry() -> PrometheusMetrics {
    PrometheusMetrics::new(BuildInfo {
        version: "1.2.3".to_owned(),
        revision: "abc".to_owned(),
    })
}

fn samples(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.starts_with('#')).collect()
}

#[test]
fn an_empty_registry_has_the_build_information_and_the_headers_only() {
    let text = registry().render();

    assert_eq!(
        samples(&text),
        [r#"service_build_info{version="1.2.3",revision="abc"} 1"#]
    );
    for name in Counter::ALL.map(Counter::name) {
        assert!(text.contains(&format!("# TYPE {name} counter\n")), "{name}");
    }
    for name in Gauge::ALL.map(Gauge::name) {
        assert!(text.contains(&format!("# TYPE {name} gauge\n")), "{name}");
    }
    for name in Histogram::ALL.map(Histogram::name) {
        assert!(
            text.contains(&format!("# TYPE {name} histogram\n")),
            "{name}"
        );
    }
    assert!(text.contains("# HELP outbox_pending Outbox messages not yet published.\n"));
}

#[test]
fn counts_per_series_and_escapes_the_label_values() {
    let metrics = registry();
    let labels = [(Label::Topic, "a\\b\"c\nd"), (Label::Reason, "ignored")];

    metrics.increment(Counter::ConsumerMessagesConsumed, &labels);
    metrics.increment(Counter::ConsumerMessagesConsumed, &labels);
    metrics.increment(Counter::OutboxPublishFailures, &[]);

    let text = metrics.render();
    assert!(text.contains(r#"consumer_messages_consumed_total{topic="a\\b\"c\nd"} 2"#));
    assert!(text.contains(r#"outbox_publish_failures_total{reason=""} 1"#));
}

#[test]
fn sets_and_adds_to_gauges() {
    let metrics = registry();

    metrics.set(Gauge::OutboxPending, 4.0);
    metrics.set(Gauge::OutboxPending, 3.0);
    metrics.add(Gauge::HttpActiveRequests, &[(Label::Method, "GET")], 3.0);
    metrics.add(Gauge::HttpActiveRequests, &[(Label::Method, "GET")], -1.0);

    let text = metrics.render();
    assert!(text.contains("\noutbox_pending 3\n"), "{text}");
    assert!(text.contains(r#"http_server_active_requests{http_request_method="GET"} 2"#));
}

#[test]
fn renders_cumulative_buckets_the_sum_and_the_count() {
    let metrics = registry();
    let labels = [
        (Label::Method, "GET"),
        (Label::Route, "/a"),
        (Label::StatusCode, "200"),
    ];

    for value in [0.005, 0.02, 60.0] {
        metrics.observe(Histogram::HttpRequestDuration, &labels, value);
    }

    let text = metrics.render();
    let series = r#"http_request_method="GET",http_route="/a",http_response_status_code="200""#;
    let name = "http_server_request_duration_seconds";
    for (bound, count) in [
        ("0.005", 1),
        ("0.01", 1),
        ("0.025", 2),
        ("10", 2),
        ("+Inf", 3),
    ] {
        let line = format!("{name}_bucket{{{series},le=\"{bound}\"}} {count}\n");
        assert!(text.contains(&line), "{line} in {text}");
    }
    assert!(text.contains(&format!("{name}_sum{{{series}}} 60.025\n")));
    assert!(text.contains(&format!("{name}_count{{{series}}} 3\n")));
}

#[test]
fn a_full_metric_gathers_new_label_values_in_the_overflow_series() {
    let metrics = registry();

    for number in 0..MAX_SERIES + 3 {
        let topic = number.to_string();
        metrics.increment(Counter::ConsumerMessagesFailed, &[(Label::Topic, &topic)]);
    }
    metrics.increment(Counter::ConsumerMessagesFailed, &[(Label::Topic, "0")]);

    let text = metrics.render();
    assert!(text.contains(r#"consumer_messages_failed_total{topic="other"} 3"#));
    assert!(text.contains(r#"consumer_messages_failed_total{topic="0"} 2"#));
    let series = samples(&text)
        .iter()
        .filter(|line| line.starts_with("consumer_messages_failed_total"))
        .count();
    assert_eq!(series, MAX_SERIES + 1);
}
