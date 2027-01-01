use super::declare_metrics;
use crate::telemetry::PrometheusMetrics;

#[test]
fn every_use_and_outcome_is_exported_at_zero_before_the_first_one() {
    let metrics = PrometheusMetrics::new();

    declare_metrics(&metrics);

    let text = metrics.render();
    let series: Vec<_> = text
        .lines()
        .filter_map(|line| line.strip_prefix("user_service_store_fallback_total"))
        .collect();
    assert_eq!(
        series,
        [
            r#"{use="lockout",outcome="failed"} 0"#,
            r#"{use="lockout",outcome="served"} 0"#,
            r#"{use="rate_limit",outcome="failed"} 0"#,
            r#"{use="rate_limit",outcome="served"} 0"#,
            r#"{use="resend",outcome="failed"} 0"#,
            r#"{use="resend",outcome="served"} 0"#,
            r#"{use="second_factor",outcome="failed"} 0"#,
            r#"{use="second_factor",outcome="served"} 0"#,
            r#"{use="social_state",outcome="failed"} 0"#,
            r#"{use="social_state",outcome="served"} 0"#,
        ]
    );
}
