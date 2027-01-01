use super::*;

#[tokio::test]
async fn the_gauge_follows_the_connections_that_are_open() {
    let registry = Arc::new(PrometheusMetrics::new());
    let metrics = Arc::<PrometheusMetrics>::clone(&registry);
    let limit = ConnectionLimit::new(2, metrics);
    let open = || {
        registry
            .render()
            .lines()
            .find_map(|line| line.strip_prefix("user_service_http_open_connections "))
            .map(str::to_owned)
    };

    let first = limit.opened(limit.place().await.unwrap());
    let second = limit.opened(limit.place().await.unwrap());
    let both = open();
    drop(first);
    let one = open();
    drop(second);
    let none = open();

    assert_eq!(
        [both.as_deref(), one.as_deref(), none.as_deref()],
        [Some("2"), Some("1"), Some("0")]
    );
}
