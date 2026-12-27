use std::path::PathBuf;

use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;

use super::*;
use crate::cli::{DatabaseArgs, ManagementArgs, WorkerArgs};
use crate::command::worker::tests::settings;
use crate::config::kafka::KafkaArgs;

/// Worker arguments whose database and broker are not there.
fn unreachable_args() -> WorkerArgs {
    WorkerArgs {
        app_env: Some("test".to_owned()),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
        kafka: KafkaArgs {
            bootstrap_servers: Some("127.0.0.1:1".to_owned()),
            delivery_timeout: Some("100".to_owned()),
            consumer_poll_wait: Some("10".to_owned()),
            ..KafkaArgs::default()
        },
        management: ManagementArgs {
            app_host: Some("127.0.0.1".to_owned()),
            app_management_port: Some("0".to_owned()),
        },
        ..WorkerArgs::default()
    }
}

#[test]
fn an_invalid_configuration_is_rejected_with_status_2() {
    let status = run(&WorkerArgs::default());

    assert_eq!(status, ExitCode::from(2));
}

#[tokio::test]
async fn the_subscribers_are_registered_over_the_real_adapters() {
    let worker = settings();
    let pool = connect_lazy(&worker.database).unwrap();

    let registered = handlers(&worker, &pool, Arc::new(PrometheusMetrics::new())).unwrap();

    assert_eq!(registered.len(), 14);
}

#[tokio::test]
async fn the_consumer_is_built_without_contacting_anything() {
    let worker = settings();
    let pool = connect_lazy(&worker.database).unwrap();

    let metrics = Arc::new(PrometheusMetrics::new());

    let built = consumer(&worker, pool, Arc::clone(&metrics));

    assert!(built.is_ok());
    let dropped = r#"user_service_consumer_messages_dropped_total{topic="user.events.v1"} 0"#;
    assert!(metrics.render().lines().any(|line| line == dropped));
}

#[tokio::test]
async fn an_avatar_directory_that_cannot_be_created_fails_the_build_of_the_consumer() {
    let mut worker = settings();
    worker.avatars.storage_driver = "local".to_owned();
    worker.avatars.storage_path = "/proc/no-such-directory/avatars".to_owned();
    let pool = connect_lazy(&worker.database).unwrap();

    let built = consumer(&worker, pool, Arc::new(PrometheusMetrics::new()));

    assert!(built.is_err());
}

#[tokio::test]
async fn a_database_url_that_cannot_be_parsed_by_the_pool_fails_the_build() {
    let mut broken = settings();
    broken.database.url = "not a url".to_owned();

    assert!(
        execute(
            &broken,
            Box::pin(std::future::ready(())),
            Arc::new(PrometheusMetrics::new())
        )
        .await
        .is_err()
    );
}

#[tokio::test(start_paused = true)]
async fn a_consumer_that_is_told_to_stop_ends_cleanly() {
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&settings(), stop, Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_ok());
}

#[test]
fn the_body_runs_the_consumer() {
    let worker = settings();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = runtime.block_on(body(&worker, stop, Arc::new(PrometheusMetrics::new())));

    assert!(outcome.is_ok());
}

#[test]
fn a_consumer_with_a_valid_configuration_starts_and_stops_on_a_signal() {
    let pid = std::process::id().to_string();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        std::process::Command::new("kill")
            .args(["-s", "TERM", &pid])
            .status()
    });
    let mut args = unreachable_args();
    let file = std::env::temp_dir().join(format!("consume-heartbeat-{}", std::process::id()));
    args.kafka.worker_heartbeat_file = Some(file.to_string_lossy().into_owned());

    let status = run(&args);

    sender.join().unwrap().unwrap();
    assert_eq!(status, ExitCode::SUCCESS);
    assert!(!PathBuf::from(&file).exists());
}

#[tokio::test]
async fn the_backlog_probe_watches_the_events_topics_and_the_dead_letters_of_the_redrive() {
    let shown = format!("{:?}", backlog_probe(&settings()));

    assert!(
        shown.contains(r#""user.events.v1", "user.events.v1.retry""#),
        "{shown}"
    );
    assert!(
        shown.contains(r#"group: "user-service.redrive", topics: ["user.events.v1.dlq"]"#),
        "{shown}"
    );
}
