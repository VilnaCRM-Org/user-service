use shared_domain::port::sampling::{PoolProbe, PoolUsage};
use test_support::log::LogRecorder;

use super::*;

#[derive(Debug)]
struct FullPool;

impl PoolProbe for FullPool {
    fn usage(&self) -> PoolUsage {
        PoolUsage {
            max: 7,
            open: 5,
            idle: 2,
        }
    }
}

#[tokio::test]
async fn the_sampler_runs_until_the_stop_flag_is_set() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let sampler = Sampler::new(
        Arc::<PrometheusMetrics>::clone(&metrics),
        Duration::from_millis(10),
    )
    .with_pool(Arc::new(FullPool));
    let (stop, stopping) = watch::channel(false);

    let task = tokio::spawn(sample_until(sampler, stopping));
    let waited = tokio::time::timeout(Duration::from_secs(5), async {
        while !metrics
            .render()
            .contains("\nuser_service_db_pool_max_connections 7\n")
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "the sampler wrote no gauge");
    assert!(!task.is_finished());
    stop.send_replace(true);

    assert!(
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .is_ok_and(|joined| joined.is_ok())
    );
}

#[test]
fn the_listening_addresses_the_mode_and_the_version_are_logged() {
    let (recorder, _guard) = LogRecorder::install();

    log_listening(
        "127.0.0.1:8080".parse().unwrap(),
        "127.0.0.1:9090".parse().unwrap(),
        "test",
    );

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::INFO);
    assert_eq!(lines[0].message, "listening");
    assert_eq!(lines[0].field("addr"), Some("127.0.0.1:8080"));
    assert_eq!(lines[0].field("management_addr"), Some("127.0.0.1:9090"));
    assert_eq!(lines[0].field("env"), Some("test"));
    assert_eq!(lines[0].field("version"), Some(env!("CARGO_PKG_VERSION")));
}
