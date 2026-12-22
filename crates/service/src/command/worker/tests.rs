use std::process::ExitCode;

use shared_domain::port::sampling::{ConsumerBacklog, ConsumerBacklogUnavailable};
use shared_domain::{Counter, Label, Metrics as _};

use super::*;
use crate::cli::{DatabaseArgs, ManagementArgs, WorkerArgs};
use crate::config::avatars::AvatarsArgs;

pub(crate) fn settings() -> WorkerSettings {
    WorkerSettings::from_args(&WorkerArgs {
        app_env: Some("test".to_owned()),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
        avatars: AvatarsArgs {
            storage_driver: Some("local".to_owned()),
            storage_path: Some(
                std::env::temp_dir()
                    .join("user-service-worker-tests-avatars")
                    .to_string_lossy()
                    .into_owned(),
            ),
            ..AvatarsArgs::default()
        },
        management: ManagementArgs {
            app_host: Some("127.0.0.1".to_owned()),
            app_management_port: Some("0".to_owned()),
        },
        ..WorkerArgs::default()
    })
    .unwrap()
}

fn succeeds(
    _settings: &WorkerSettings,
    _stop: Stop,
    _metrics: Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async { Ok(()) })
}

fn fails(
    _settings: &WorkerSettings,
    _stop: Stop,
    _metrics: Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async { Err("boom".into()) })
}

fn waits_for_the_signal(
    _settings: &WorkerSettings,
    stop: Stop,
    _metrics: Arc<PrometheusMetrics>,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async move {
        let pid = std::process::id().to_string();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::process::Command::new("kill")
                .args(["-s", "TERM", &pid])
                .status()
        });
        stop.await;
        sender.join().unwrap().unwrap();
        Ok(())
    })
}

#[test]
fn a_body_that_returns_is_a_success() {
    assert_eq!(run(&settings(), "test", succeeds), ExitCode::SUCCESS);
}

#[test]
fn a_body_that_fails_is_a_failure() {
    assert_eq!(run(&settings(), "test", fails), ExitCode::FAILURE);
}

#[test]
fn a_worker_stops_on_sigterm() {
    assert_eq!(
        run(&settings(), "test", waits_for_the_signal),
        ExitCode::SUCCESS
    );
}

#[test]
fn a_log_filter_that_cannot_be_installed_is_a_failure() {
    let mut broken = settings();
    broken.log_level = "info[".to_owned();

    assert_eq!(run(&broken, "test", succeeds), ExitCode::FAILURE);
}

/// A port that nothing listens on now.
#[expect(
    clippy::disallowed_methods,
    reason = "the test asks the system for a free port"
)]
async fn free_port() -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    listener.local_addr().unwrap().port()
}

/// The raw answer to `GET /metrics` on `port`.
#[expect(
    clippy::disallowed_methods,
    reason = "the test is a client of the management listener"
)]
async fn scrape(port: u16) -> std::io::Result<String> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
    socket
        .write_all(b"GET /metrics HTTP/1.1\r\nHost: worker\r\nConnection: close\r\n\r\n")
        .await?;
    let mut answer = String::new();
    socket.read_to_string(&mut answer).await?;
    Ok(answer)
}

fn management(port: u16) -> Management {
    Management {
        host: "127.0.0.1".parse().unwrap(),
        port,
    }
}

#[tokio::test]
async fn the_registry_is_served_while_the_work_runs_and_the_listener_closes_after_it() {
    let port = free_port().await;
    let registry = Arc::new(PrometheusMetrics::new());
    registry.increment(Counter::OutboxPublishFailures, &[(Label::Reason, "broker")]);

    let served = with_metrics(management(port), Arc::clone(&registry), async move {
        let answer = scrape(port).await?;
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.contains("user_service_outbox_publish_failures_total{reason=\"broker\"} 1"));
        Ok(())
    })
    .await;

    served.unwrap();
    assert!(scrape(port).await.is_err());
}

#[tokio::test]
async fn the_error_of_the_work_is_the_error_of_the_worker_and_the_listener_still_closes() {
    let port = free_port().await;

    let failed = with_metrics(
        management(port),
        Arc::new(PrometheusMetrics::new()),
        async { Err::<(), BoxError>("boom".into()) },
    )
    .await;

    assert_eq!(failed.unwrap_err().to_string(), "boom");
    assert!(scrape(port).await.is_err());
}

#[tokio::test]
async fn a_management_port_that_is_taken_fails_the_worker_before_the_work_starts() {
    let taken = free_port().await;
    let _holder = serve::bind("127.0.0.1".parse().unwrap(), taken)
        .await
        .unwrap();

    let failed = with_metrics(
        management(taken),
        Arc::new(PrometheusMetrics::new()),
        async { Err::<(), BoxError>("the work started".into()) },
    )
    .await;

    assert_ne!(failed.unwrap_err().to_string(), "the work started");
}

#[tokio::test(start_paused = true)]
async fn the_pool_gauges_are_sampled_until_the_task_is_aborted() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let pool = shared_infrastructure::persistence::connect_lazy(&settings().database).unwrap();

    let sampling = sample_pool(&metrics, &pool);
    tokio::time::sleep(Duration::from_secs(1)).await;
    sampling.abort();

    let text = metrics.render();
    assert!(
        text.contains("\nuser_service_db_pool_max_connections 10\n"),
        "{text}"
    );
    assert!(sampling.await.unwrap_err().is_cancelled());
}

/// Answers one backlog.
#[derive(Debug)]
struct Waiting;

#[async_trait::async_trait]
impl ConsumerBacklogProbe for Waiting {
    async fn backlog(&self) -> Result<ConsumerBacklog, ConsumerBacklogUnavailable> {
        Ok(ConsumerBacklog {
            lag: 5,
            dead_letters: 1,
        })
    }
}

#[tokio::test(start_paused = true)]
async fn the_consumer_gauges_are_sampled_with_the_pool_gauges() {
    let metrics = Arc::new(PrometheusMetrics::new());
    let pool = shared_infrastructure::persistence::connect_lazy(&settings().database).unwrap();

    let sampling = sample_consumer(&metrics, &pool, Arc::new(Waiting));
    tokio::time::sleep(Duration::from_secs(1)).await;
    sampling.abort();

    let text = metrics.render();
    assert!(text.contains("\nuser_service_consumer_lag 5\n"), "{text}");
    assert!(
        text.contains("\nuser_service_dead_letter_messages 1\n"),
        "{text}"
    );
}

#[test]
fn the_metrics_address_is_logged() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    log_metrics_listening("127.0.0.1:9090".parse().unwrap());

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::INFO);
    assert_eq!(lines[0].message, "metrics listening");
    assert_eq!(lines[0].field("addr"), Some("127.0.0.1:9090"));
}

#[test]
fn a_failed_worker_is_logged_with_its_name_and_error() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    log_failed("reap", &"boom".into());

    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::ERROR);
    assert_eq!(lines[0].message, "worker failed");
    assert_eq!(lines[0].field("command"), Some("reap"));
    assert_eq!(lines[0].field("error"), Some("boom"));
}
