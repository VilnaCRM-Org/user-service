use std::path::PathBuf;

use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;

use super::*;
use crate::cli::{DatabaseArgs, ManagementArgs, WorkerArgs};
use crate::command::worker::tests::settings;

#[test]
fn an_invalid_configuration_is_rejected_with_status_2() {
    let status = run(&WorkerArgs::default());

    assert_eq!(status, ExitCode::from(2));
}

#[tokio::test]
async fn the_relay_is_built_without_contacting_anything() {
    let worker = settings();
    let pool = connect_lazy(&worker.database).unwrap();

    let _built = relay(&worker, pool, Arc::new(PrometheusMetrics::new()));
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
async fn a_round_against_an_unreachable_database_beats_and_ends_when_told_to_stop() {
    let mut worker = settings();
    let file = std::env::temp_dir().join(format!("relay-heartbeat-{}", std::process::id()));
    worker.kafka.worker_heartbeat_file = file.to_string_lossy().into_owned();
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&worker, stop, Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_ok());
    assert!(PathBuf::from(&worker.kafka.worker_heartbeat_file).exists());
    drop(std::fs::remove_file(file));
}

#[test]
fn the_body_runs_the_relay() {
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
fn a_worker_with_a_valid_configuration_starts_and_stops_on_a_signal() {
    let pid = std::process::id().to_string();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        std::process::Command::new("kill")
            .args(["-s", "TERM", &pid])
            .status()
    });
    let args = WorkerArgs {
        app_env: Some("test".to_owned()),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
        management: ManagementArgs {
            app_host: Some("127.0.0.1".to_owned()),
            app_management_port: Some("0".to_owned()),
        },
        ..WorkerArgs::default()
    };

    let status = run(&args);

    sender.join().unwrap().unwrap();
    assert_eq!(status, ExitCode::SUCCESS);
}
