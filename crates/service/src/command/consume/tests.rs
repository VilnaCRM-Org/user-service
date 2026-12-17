use std::path::PathBuf;

use super::*;
use crate::cli::{DatabaseArgs, WorkerArgs};
use crate::command::worker::tests::settings;
use crate::config::kafka::KafkaArgs;

/// Worker arguments whose database and broker are not there.
fn unreachable_args() -> WorkerArgs {
    WorkerArgs {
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
        ..WorkerArgs::default()
    }
}

#[test]
fn an_invalid_configuration_is_rejected_with_status_2() {
    let status = run(&WorkerArgs::default());

    assert_eq!(status, ExitCode::from(2));
}

#[test]
fn no_subscriber_is_registered_yet() {
    assert!(handlers().is_empty());
}

#[tokio::test]
async fn the_consumer_is_built_without_contacting_anything() {
    let built = consumer(&settings());

    assert!(built.is_ok());
}

#[tokio::test]
async fn a_database_url_that_cannot_be_parsed_by_the_pool_fails_the_build() {
    let mut broken = settings();
    broken.database.url = "not a url".to_owned();

    assert!(consumer(&broken).is_err());
}

#[tokio::test(start_paused = true)]
async fn a_consumer_that_is_told_to_stop_ends_cleanly() {
    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&settings(), stop).await;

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

    let outcome = runtime.block_on(body(&worker, stop));

    assert!(outcome.is_ok());
}

#[test]
fn a_consumer_with_a_valid_configuration_starts_and_stops_on_a_signal() {
    let pid = std::process::id().to_string();
    let sender = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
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
