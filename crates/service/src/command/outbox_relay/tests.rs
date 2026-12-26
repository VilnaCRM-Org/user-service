use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use krafka::testing::FakeBroker;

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

    let beat = Arc::new(heartbeat(&worker, Arc::new(AtomicBool::new(false))));
    let _built = relay(&worker, pool, Arc::new(PrometheusMetrics::new()), beat);
}

/// A heartbeat file of this test alone.
fn heartbeat_file(worker: &mut WorkerSettings, name: &str) -> PathBuf {
    let file = std::env::temp_dir().join(format!("relay-{name}-{}", std::process::id()));
    worker.kafka.worker_heartbeat_file = file.to_string_lossy().into_owned();
    drop(std::fs::remove_file(&file));
    file
}

#[test]
fn the_heartbeat_is_withheld_until_the_broker_has_answered() {
    let mut worker = settings();
    let file = heartbeat_file(&mut worker, "withheld");
    let proven = Arc::new(AtomicBool::new(false));
    let beat = heartbeat(&worker, Arc::clone(&proven));

    beat.beat();
    assert!(!file.exists());

    proven.store(true, Ordering::Relaxed);
    beat.beat();
    assert!(file.exists());
    drop(std::fs::remove_file(file));
}

#[tokio::test]
async fn a_broker_that_answers_is_proven_and_beaten_at_once() {
    let broker = Arc::new(FakeBroker::start_in_memory(1));
    let fake = Arc::clone(&broker);
    let mut worker = settings();
    let file = heartbeat_file(&mut worker, "proven");
    let proven = Arc::new(AtomicBool::new(false));

    prove_broker(
        KrafkaMetadata::with_builder(worker.client.clone(), move || fake.kafka()),
        Arc::new(heartbeat(&worker, Arc::clone(&proven))),
    )
    .await;

    assert!(proven.load(Ordering::Relaxed));
    assert!(file.exists());
    drop(std::fs::remove_file(file));
}

#[tokio::test(start_paused = true)]
async fn a_broker_that_does_not_answer_is_never_proven() {
    let mut worker = settings();
    worker.client.bootstrap_servers = "127.0.0.1:1".to_owned();
    let proven = Arc::new(AtomicBool::new(false));
    let proving = prove_broker(
        KrafkaMetadata::new(worker.client.clone()),
        Arc::new(heartbeat(&worker, Arc::clone(&proven))),
    );

    let waited = tokio::time::timeout(BROKER_RETRY * 3, proving).await;

    assert!(waited.is_err());
    assert!(!proven.load(Ordering::Relaxed));
}

#[tokio::test(start_paused = true)]
async fn a_broker_that_answers_late_is_asked_again() {
    let broker = Arc::new(FakeBroker::start_in_memory(1));
    let fake = Arc::clone(&broker);
    let calls = AtomicUsize::new(0);
    let mut worker = settings();
    let file = heartbeat_file(&mut worker, "late");
    let proven = Arc::new(AtomicBool::new(false));
    let beat = Arc::new(heartbeat(&worker, Arc::clone(&proven)));

    prove_broker(
        KrafkaMetadata::with_builder(worker.client.clone(), move || {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                krafka::Kafka::builder("127.0.0.1:1")
            } else {
                fake.kafka()
            }
        }),
        beat,
    )
    .await;

    assert!(proven.load(Ordering::Relaxed));
    drop(std::fs::remove_file(file));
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
async fn a_round_without_a_broker_answer_ends_when_told_to_stop_and_does_not_beat() {
    let mut worker = settings();
    let file = heartbeat_file(&mut worker, "unproven");
    worker.client.bootstrap_servers = "127.0.0.1:1".to_owned();
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&worker, stop, Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_ok());
    assert!(!file.exists());
}

#[tokio::test(start_paused = true)]
async fn the_heartbeat_of_an_earlier_process_is_removed_at_start() {
    let mut worker = settings();
    let file = heartbeat_file(&mut worker, "earlier");
    std::fs::write(&file, b"").unwrap();
    worker.client.bootstrap_servers = "127.0.0.1:1".to_owned();
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&worker, stop, Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_ok());
    assert!(!file.exists());
}

#[tokio::test]
async fn a_heartbeat_file_that_cannot_be_removed_stops_the_relay() {
    let mut worker = settings();
    worker.kafka.worker_heartbeat_file = std::env::temp_dir().to_string_lossy().into_owned();
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&worker, stop, Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_err());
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
        std::thread::sleep(Duration::from_millis(500));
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
