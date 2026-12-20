use std::process::ExitCode;

use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;

use super::*;
use crate::cli::{DatabaseArgs, MailRelayArgs, ManagementArgs};
use crate::config::mail::MailArgs;

fn args() -> MailRelayArgs {
    MailRelayArgs {
        app_env: Some("test".to_owned()),
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
        mail: MailArgs {
            payload_encryption_key: Some("a-key-for-the-tests".to_owned()),
            smtp_host: Some("127.0.0.1".to_owned()),
            smtp_port: Some("1".to_owned()),
            ..MailArgs::default()
        },
        management: ManagementArgs {
            app_host: Some("127.0.0.1".to_owned()),
            app_management_port: Some("0".to_owned()),
        },
        ..MailRelayArgs::default()
    }
}

fn settings() -> MailWorkerSettings {
    MailWorkerSettings::from_args(&args()).unwrap()
}

#[test]
fn an_invalid_configuration_is_rejected_with_status_2() {
    assert_eq!(run(&MailRelayArgs::default()), ExitCode::from(2));
}

#[test]
fn the_payload_key_is_required() {
    let mut without = args();
    without.mail.payload_encryption_key = None;

    let errors = MailWorkerSettings::from_args(&without).unwrap_err();

    assert!(
        errors
            .problems()
            .iter()
            .any(|problem| problem.variable == "MAIL_PAYLOAD_ENCRYPTION_KEY")
    );
}

#[test]
fn the_heartbeat_file_defaults_and_must_not_be_blank() {
    assert_eq!(
        settings().heartbeat_file,
        "/tmp/user-service-worker.heartbeat"
    );
    let mut blank = args();
    blank.heartbeat_file = Some(" ".to_owned());

    assert!(MailWorkerSettings::from_args(&blank).is_err());
}

#[test]
fn the_encryption_names_of_the_mail_group_map_to_the_transport_security() {
    for (name, expected) in [
        ("none", SmtpEncryption::None),
        ("starttls", SmtpEncryption::StartTls),
        ("tls", SmtpEncryption::Tls),
    ] {
        let mut worker = args();
        worker.mail.smtp_encryption = Some(name.to_owned());
        let settings = MailWorkerSettings::from_args(&worker).unwrap();

        assert_eq!(smtp(&settings.mail).encryption, expected);
    }
}

#[tokio::test]
async fn the_relay_is_built_without_contacting_anything() {
    let worker = settings();
    let pool = connect_lazy(&worker.database).unwrap();

    assert!(relay(&worker, pool).is_ok());
}

#[tokio::test]
async fn a_database_url_that_cannot_be_parsed_by_the_pool_fails_the_build() {
    let mut broken = settings();
    broken.database.url = "not a url".to_owned();

    let stop: Stop = Box::pin(std::future::ready(()));

    let outcome = execute(&broken, stop, &Arc::new(PrometheusMetrics::new())).await;

    assert!(outcome.is_err());
}

#[tokio::test]
async fn a_sender_that_is_not_an_address_fails_the_build() {
    let mut broken = settings();
    broken.mail.sender = "not an address".to_owned();
    let pool = connect_lazy(&broken.database).unwrap();

    assert!(relay(&broken, pool).is_err());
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
    let mut worker = args();
    let file = std::env::temp_dir().join(format!("mail-relay-heartbeat-{}", std::process::id()));
    worker.heartbeat_file = Some(file.to_string_lossy().into_owned());

    let status = run(&worker);

    sender.join().unwrap().unwrap();
    assert_eq!(status, ExitCode::SUCCESS);
    assert!(file.exists());
    drop(std::fs::remove_file(file));
}

#[test]
fn a_worker_that_cannot_start_exits_with_status_1() {
    let mut worker = args();
    worker.mail.sender = Some("not an address".to_owned());

    assert_eq!(run(&worker), ExitCode::FAILURE);
}
