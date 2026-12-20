use std::io::Write;
use std::process::ExitCode;

use super::*;
use crate::cli::{DatabaseArgs, WorkerArgs};

/// 2027-01-10 12:00:00 UTC.
fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_799_582_400).unwrap()
}

fn args(before: Option<&str>) -> ReapArgs {
    ReapArgs {
        worker: WorkerArgs {
            app_env: Some("test".to_owned()),
            database: DatabaseArgs {
                url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
                acquire_timeout: Some("100ms".to_owned()),
                ..DatabaseArgs::default()
            },
            ..WorkerArgs::default()
        },
        before: before.map(str::to_owned),
    }
}

#[test]
fn without_before_the_cutoff_is_now() {
    assert_eq!(before(None, now()), Ok(now()));
}

#[test]
fn an_instant_in_the_past_is_the_cutoff() {
    assert_eq!(
        before(Some("2027-01-10T11:00:00Z"), now()),
        Ok(now() - time::Duration::HOUR)
    );
    assert_eq!(before(Some("2027-01-10T12:00:00Z"), now()), Ok(now()));
}

#[test]
fn an_instant_that_is_not_rfc_3339_names_the_option() {
    let error = before(Some("yesterday"), now()).unwrap_err();

    assert_eq!(error, BeforeError::Format);
    assert!(
        error
            .to_string()
            .starts_with("--before must be an RFC 3339")
    );
}

#[test]
fn an_instant_in_the_future_would_remove_live_rows_and_is_refused() {
    let error = before(Some("2027-01-10T12:00:01Z"), now()).unwrap_err();

    assert_eq!(error, BeforeError::Future);
    assert_eq!(error.to_string(), "--before must not be in the future");
}

#[test]
fn the_summary_has_a_line_per_table_and_the_total() {
    let summary = summarize(&[("auth_sessions", Ok(3)), ("oauth2_access_tokens", Ok(4))]);

    assert_eq!(
        summary,
        Summary {
            lines: vec![
                "auth_sessions: 3".to_owned(),
                "oauth2_access_tokens: 4".to_owned(),
                "reaped 7 row(s)".to_owned(),
            ],
            failed: vec![],
        }
    );
}

#[test]
fn a_failed_table_is_named_and_the_others_still_count() {
    let summary = summarize(&[
        ("auth_sessions", Err("closed".to_owned())),
        ("outbox_messages", Ok(2)),
    ]);

    assert_eq!(summary.failed, vec!["auth_sessions"]);
    assert_eq!(summary.lines[0], "auth_sessions: failed");
    assert_eq!(summary.lines[2], "reaped 2 row(s)");
}

#[test]
fn a_clean_run_prints_the_lines_and_succeeds() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = finish(Ok(vec![("auth_sessions", Ok(1))]), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::SUCCESS);
    assert_eq!(
        String::from_utf8(stdout).unwrap(),
        "auth_sessions: 1\nreaped 1 row(s)\n"
    );
    assert_eq!(stderr.len(), 0);
}

#[test]
fn a_failed_table_is_status_1_with_one_error_line() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = finish(
        Ok(vec![
            ("auth_sessions", Err("x".to_owned())),
            ("auth_refresh_tokens", Err("x".to_owned())),
        ]),
        &mut stdout,
        &mut stderr,
    );

    assert_eq!(status, ExitCode::FAILURE);
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "error: reap failed for auth_sessions, auth_refresh_tokens\n"
    );
}

#[test]
fn a_run_that_could_not_start_is_status_1() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = finish(Err("no pool".into()), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::FAILURE);
    assert_eq!(String::from_utf8(stderr).unwrap(), "error: no pool\n");
}

struct Broken;

impl Write for Broken {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_closed_output_is_status_1() {
    let mut stderr = Vec::new();

    let status = finish(Ok(vec![]), &mut Broken, &mut stderr);

    assert_eq!(status, ExitCode::FAILURE);
    assert_eq!(String::from_utf8(stderr).unwrap(), "error: closed\n");
}

#[test]
fn an_unusable_before_is_status_2() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(Some("soon")), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout.len(), 0);
    assert!(
        String::from_utf8(stderr)
            .unwrap()
            .starts_with("error: --before")
    );
}

#[test]
fn an_invalid_configuration_is_status_2() {
    let mut invalid = args(None);
    invalid.worker.database.url = None;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&invalid, &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
}

#[test]
fn a_run_against_an_unreachable_database_fails_every_table_with_status_1() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(None), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::FAILURE);
    let printed = String::from_utf8(stdout).unwrap();
    assert!(printed.contains("auth_sessions: failed"));
    assert!(printed.contains("oauth2_authorization_codes: failed"));
    assert!(printed.contains("unconfirmed_accounts: failed"));
    assert!(printed.ends_with("reaped 0 row(s)\n"));
    assert!(
        String::from_utf8(stderr)
            .unwrap()
            .starts_with("error: reap failed for ")
    );
}

#[test]
fn a_published_outbox_row_is_kept_for_the_configured_days() {
    let mut settings = WorkerSettings::from_args(&args(None).worker).unwrap();

    assert_eq!(
        retention(&settings).outbox_published,
        Duration::from_hours(24 * 14)
    );

    settings.kafka.outbox_retention_days = 3;

    assert_eq!(
        retention(&settings).outbox_published,
        Duration::from_hours(72)
    );
}

#[test]
fn every_table_is_logged_with_its_outcome() {
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    let _summary = summarize(&[
        ("auth_sessions", Ok(3)),
        ("outbox_messages", Err("closed".to_owned())),
    ]);

    let lines = recorder.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].level, tracing::Level::INFO);
    assert_eq!(lines[0].message, "reaped");
    assert_eq!(lines[0].field("table"), Some("auth_sessions"));
    assert_eq!(lines[0].field("deleted"), Some("3"));
    assert_eq!(lines[1].level, tracing::Level::ERROR);
    assert_eq!(lines[1].message, "reap failed");
    assert_eq!(lines[1].field("table"), Some("outbox_messages"));
    assert_eq!(lines[1].field("error"), Some("closed"));
}
