use std::process::ExitCode;

use super::*;
use crate::cli::{DatabaseArgs, WorkerArgs};

pub(crate) fn settings() -> WorkerSettings {
    WorkerSettings::from_args(&WorkerArgs {
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
        ..WorkerArgs::default()
    })
    .unwrap()
}

fn succeeds(
    _settings: &WorkerSettings,
    _stop: Stop,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async { Ok(()) })
}

fn fails(
    _settings: &WorkerSettings,
    _stop: Stop,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async { Err("boom".into()) })
}

fn waits_for_the_signal(
    _settings: &WorkerSettings,
    stop: Stop,
) -> Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + '_>> {
    Box::pin(async move {
        let pid = std::process::id().to_string();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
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
