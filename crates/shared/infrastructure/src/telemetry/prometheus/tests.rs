use std::sync::Arc;

use shared_domain::{Counter, Gauge, Histogram, Label, Metrics as _};

use super::{MAX_SERIES, OVERFLOW_VALUE, PrometheusMetrics};

fn lines(metrics: &PrometheusMetrics) -> Vec<String> {
    metrics.render().lines().map(str::to_owned).collect()
}

#[test]
fn a_declared_series_is_exported_at_zero_and_keeps_what_it_counted() {
    let metrics = PrometheusMetrics::new();
    let labels = [(Label::Topic, "user.events.v1")];
    let line = |count: u32| {
        format!("user_service_consumer_messages_dropped_total{{topic=\"user.events.v1\"}} {count}")
    };

    metrics.declare(Counter::ConsumerMessagesDropped, &labels);
    let declared = metrics.render();
    metrics.increment(Counter::ConsumerMessagesDropped, &labels);
    metrics.declare(Counter::ConsumerMessagesDropped, &labels);

    assert!(declared.lines().any(|seen| seen == line(0)));
    assert!(metrics.render().lines().any(|seen| seen == line(1)));
}

#[test]
fn exposes_every_metric_of_the_catalogue_from_the_start() {
    let text = PrometheusMetrics::new().render();

    for counter in Counter::ALL {
        assert!(
            text.contains(&format!("# HELP {} ", counter.name())),
            "{counter:?}"
        );
        assert!(text.contains(&format!("# TYPE {} counter", counter.name())));
    }
    for gauge in Gauge::ALL {
        assert!(text.contains(&format!("# TYPE {} gauge", gauge.name())));
        assert!(text.contains(&format!("\n{} 0\n", gauge.name())));
    }
    for histogram in Histogram::ALL {
        assert!(text.contains(&format!("# TYPE {} histogram", histogram.name())));
    }
    assert!(text.contains("\nuser_service_users_registered_total 0\n"));
}

#[test]
fn a_labelled_counter_has_no_sample_before_its_first_increment() {
    let text = PrometheusMetrics::new().render();

    assert!(!text.contains("user_service_endpoint_invocations_total{"));
    assert!(!text.contains("\nuser_service_endpoint_invocations_total "));
}

#[test]
fn counts_a_counter_without_labels() {
    let metrics = PrometheusMetrics::new();

    metrics.increment(Counter::UsersRegistered, &[]);
    metrics.increment(Counter::UsersRegistered, &[(Label::Endpoint, "ignored")]);

    assert!(lines(&metrics).contains(&"user_service_users_registered_total 2".to_owned()));
}

#[test]
fn counts_one_series_per_label_set_in_label_order() {
    let metrics = PrometheusMetrics::new();
    let get = [(Label::Operation, "get"), (Label::Endpoint, "/api/users")];

    metrics.increment(Counter::EndpointInvocations, &get);
    metrics.increment(Counter::EndpointInvocations, &get);
    metrics.increment(
        Counter::EndpointInvocations,
        &[(Label::Endpoint, "/api/users"), (Label::Operation, "post")],
    );

    let lines = lines(&metrics);
    assert!(
        lines.contains(
            &r#"user_service_endpoint_invocations_total{endpoint="/api/users",operation="get"} 2"#
                .to_owned()
        )
    );
    assert!(
        lines.contains(
            &r#"user_service_endpoint_invocations_total{endpoint="/api/users",operation="post"} 1"#
                .to_owned()
        )
    );
}

#[test]
fn a_missing_label_reads_as_empty() {
    let metrics = PrometheusMetrics::new();

    metrics.increment(Counter::EndpointOperations, &[(Label::Status, "2xx")]);

    assert!(
        lines(&metrics).contains(
            &r#"user_service_endpoint_operations_total{endpoint="",operation="",status="2xx"} 1"#
                .to_owned()
        )
    );
}

#[test]
fn escapes_label_values() {
    let metrics = PrometheusMetrics::new();

    metrics.increment(
        Counter::EventSubscriberFailures,
        &[(Label::Subscriber, "a\\b\"c\nd")],
    );

    assert!(lines(&metrics).contains(
        &r#"user_service_event_subscriber_failures_total{subscriber="a\\b\"c\nd"} 1"#.to_owned()
    ));
}

#[test]
fn a_label_that_takes_unbounded_values_stops_at_the_series_cap() {
    let metrics = PrometheusMetrics::new();

    for index in 0..MAX_SERIES + 10 {
        let reason = format!("reason-{index}");
        metrics.increment(Counter::OutboxPublishFailures, &[(Label::Reason, &reason)]);
    }
    metrics.increment(
        Counter::OutboxPublishFailures,
        &[(Label::Reason, "reason-0")],
    );

    let samples = lines(&metrics)
        .into_iter()
        .filter(|line| line.starts_with("user_service_outbox_publish_failures_total{"))
        .count();
    assert_eq!(samples, MAX_SERIES + 1);
    assert!(lines(&metrics).contains(&format!(
        "user_service_outbox_publish_failures_total{{reason=\"{OVERFLOW_VALUE}\"}} 10"
    )));
    assert!(
        lines(&metrics).contains(
            &"user_service_outbox_publish_failures_total{reason=\"reason-0\"} 2".to_owned()
        )
    );
}

#[test]
fn sets_a_gauge() {
    let metrics = PrometheusMetrics::new();

    metrics.set(Gauge::OutboxPending, 12.0);
    metrics.set(Gauge::OutboxPending, 7.5);

    assert!(lines(&metrics).contains(&"user_service_outbox_pending 7.5".to_owned()));
}

#[tokio::test]
async fn concurrent_increments_are_all_counted() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let metrics = Arc::clone(&metrics);
            tokio::spawn(async move {
                for _ in 0..100 {
                    metrics.increment(Counter::UsersUpdated, &[]);
                }
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }

    assert!(lines(&metrics).contains(&"user_service_users_updated_total 800".to_owned()));
}

#[test]
fn survives_a_poisoned_lock() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let poisoner = Arc::clone(&metrics);
    drop(
        std::thread::spawn(move || {
            let _guard = poisoner.registry();
            panic!("poison the lock");
        })
        .join(),
    );

    metrics.increment(Counter::UsersRegistered, &[]);

    assert!(lines(&metrics).contains(&"user_service_users_registered_total 1".to_owned()));
}

#[test]
fn a_histogram_has_no_sample_before_its_first_observation() {
    let text = PrometheusMetrics::new().render();

    assert!(!text.contains("user_service_http_request_duration_seconds_bucket"));
    assert!(!text.contains("user_service_http_request_duration_seconds_count"));
}

#[test]
fn observes_into_cumulative_buckets_with_sum_and_count() {
    let metrics = PrometheusMetrics::new();
    let labels = [
        (Label::Endpoint, "/api/users"),
        (Label::Operation, "get"),
        (Label::Status, "2xx"),
    ];

    metrics.observe(Histogram::HttpRequestDuration, &labels, 0.004);
    metrics.observe(Histogram::HttpRequestDuration, &labels, 0.3);
    metrics.observe(Histogram::HttpRequestDuration, &labels, 60.0);

    let lines = lines(&metrics);
    let series = r#"endpoint="/api/users",operation="get",status="2xx""#;
    let name = "user_service_http_request_duration_seconds";
    for (bound, count) in [
        ("0.005", 1),
        ("0.25", 1),
        ("0.5", 2),
        ("10", 2),
        ("+Inf", 3),
    ] {
        assert!(
            lines.contains(&format!("{name}_bucket{{{series},le=\"{bound}\"}} {count}")),
            "{bound}"
        );
    }
    assert!(lines.contains(&format!("{name}_sum{{{series}}} 60.304")));
    assert!(lines.contains(&format!("{name}_count{{{series}}} 3")));
}

#[test]
fn a_histogram_stops_at_the_series_cap() {
    let metrics = PrometheusMetrics::new();

    for index in 0..MAX_SERIES + 5 {
        let route = format!("/route-{index}");
        metrics.observe(
            Histogram::HttpRequestDuration,
            &[(Label::Endpoint, &route)],
            0.1,
        );
    }
    metrics.observe(
        Histogram::HttpRequestDuration,
        &[(Label::Endpoint, "/route-0")],
        0.1,
    );

    let lines = lines(&metrics);
    let counts = lines
        .iter()
        .filter(|line| line.starts_with("user_service_http_request_duration_seconds_count{"))
        .count();
    assert_eq!(counts, MAX_SERIES + 1);
    assert!(lines.contains(&format!(
        "user_service_http_request_duration_seconds_count{{endpoint=\"{OVERFLOW_VALUE}\",operation=\"{OVERFLOW_VALUE}\",status=\"{OVERFLOW_VALUE}\"}} 5"
    )));
}

/// The names an operator can scrape, written out: a metric that is added, renamed or removed
/// changes this list on purpose, together with the dashboards and alerts that read it.
#[test]
fn the_exposed_metric_names_are_this_literal_catalogue() {
    let text = PrometheusMetrics::new().render();

    let mut exposed: Vec<(String, String)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("# TYPE "))
        .filter_map(|rest| rest.split_once(' '))
        .map(|(name, kind)| (name.to_owned(), kind.to_owned()))
        .collect();
    exposed.sort();

    let expected = [
        ("user_service_account_lockouts_total", "counter"),
        ("user_service_client_address_fallbacks_total", "counter"),
        (
            "user_service_consumer_backlog_last_success_timestamp_seconds",
            "gauge",
        ),
        ("user_service_consumer_lag", "gauge"),
        ("user_service_consumer_last_poll_timestamp_seconds", "gauge"),
        (
            "user_service_consumer_last_processed_timestamp_seconds",
            "gauge",
        ),
        ("user_service_consumer_messages_consumed_total", "counter"),
        ("user_service_consumer_messages_dropped_total", "counter"),
        ("user_service_consumer_messages_failed_total", "counter"),
        ("user_service_db_pool_idle_connections", "gauge"),
        ("user_service_db_pool_in_use_connections", "gauge"),
        ("user_service_db_pool_max_connections", "gauge"),
        ("user_service_db_pool_open_connections", "gauge"),
        ("user_service_dead_letter_messages", "gauge"),
        ("user_service_endpoint_invocations_total", "counter"),
        ("user_service_endpoint_operations_total", "counter"),
        ("user_service_event_subscriber_failures_total", "counter"),
        ("user_service_http_open_connections", "gauge"),
        ("user_service_http_request_duration_seconds", "histogram"),
        (
            "user_service_mail_deliveries_failed_unacknowledged",
            "gauge",
        ),
        ("user_service_mail_delivery_backlog", "gauge"),
        ("user_service_outbox_oldest_age_seconds", "gauge"),
        ("user_service_outbox_pending", "gauge"),
        ("user_service_outbox_publish_failures_total", "counter"),
        ("user_service_password_reset_requests_total", "counter"),
        ("user_service_rate_limit_rejections_total", "counter"),
        ("user_service_rate_limit_store_failures_total", "counter"),
        ("user_service_signup_mail_daily_limit", "gauge"),
        ("user_service_signup_mails_today", "gauge"),
        ("user_service_store_fallback_duration_seconds", "histogram"),
        ("user_service_store_fallback_total", "counter"),
        ("user_service_users_registered_total", "counter"),
        ("user_service_users_updated_total", "counter"),
        ("user_service_valkey_breaker_open", "gauge"),
        ("user_service_valkey_breaker_opened_total", "counter"),
        ("user_service_valkey_call_duration_seconds", "histogram"),
        ("user_service_valkey_call_failures_total", "counter"),
    ];
    let expected: Vec<(String, String)> = expected
        .into_iter()
        .map(|(name, kind)| (name.to_owned(), kind.to_owned()))
        .collect();
    assert_eq!(exposed, expected);
}

#[test]
fn a_histogram_without_labels_is_exported_at_zero_from_the_start() {
    let text = PrometheusMetrics::new().render();

    assert!(text.contains("\nuser_service_store_fallback_duration_seconds_count 0\n"));
    assert!(
        text.contains("\nuser_service_store_fallback_duration_seconds_bucket{le=\"+Inf\"} 0\n")
    );
}
