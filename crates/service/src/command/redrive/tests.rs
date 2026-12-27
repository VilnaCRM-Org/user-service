use super::*;
use crate::cli::{DatabaseArgs, WorkerArgs};
use crate::config::kafka::KafkaArgs;

fn args(dry_run: bool) -> RedriveArgs {
    RedriveArgs {
        worker: WorkerArgs {
            app_env: Some("test".to_owned()),
            database: DatabaseArgs {
                url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
                ..DatabaseArgs::default()
            },
            kafka: KafkaArgs {
                bootstrap_servers: Some("127.0.0.1:1".to_owned()),
                delivery_timeout: Some("100".to_owned()),
                ..KafkaArgs::default()
            },
            ..WorkerArgs::default()
        },
        topic: "user.events.v1".to_owned(),
        limit: 5,
        dry_run,
        from_oldest: false,
    }
}

fn entry(event_id: Option<&str>) -> RedriveEntry {
    RedriveEntry {
        topic: "user.events.v1.dlq".to_owned(),
        position: (2, 41),
        event_id: event_id.map(str::to_owned),
        event_type: event_id.map(|_| "user.registered".to_owned()),
        error_class: Some("transient".to_owned()),
        attempts: None,
        omitted: None,
    }
}

#[test]
fn a_dead_letter_is_one_line_with_a_dash_for_a_missing_header() {
    assert_eq!(
        line(&entry(Some("e1"))),
        "user.events.v1.dlq[2]@41 event_id=e1 type=user.registered class=transient attempts=-"
    );
    assert_eq!(
        line(&entry(None)),
        "user.events.v1.dlq[2]@41 event_id=- type=- class=transient attempts=-"
    );
}

#[test]
fn a_dry_run_ends_with_the_number_listed_and_a_redrive_with_the_number_republished() {
    let report = RedriveReport {
        entries: vec![entry(Some("e1")), entry(Some("e2"))],
        republished: 2,
        never_committed: false,
        skipped: 0,
    };

    assert!(render(&report, true).ends_with("\nlisted 2 message(s)"));
    assert!(render(&report, false).ends_with("\nredriven 2 message(s)"));
    assert_eq!(render(&report, true).lines().count(), 3);
}

#[test]
fn a_dead_letter_without_its_value_names_where_the_value_is_and_is_counted_as_skipped() {
    let omitted = RedriveEntry {
        omitted: Some(Omitted {
            bytes: "70000".to_owned(),
            source: ("user.events.v1".to_owned(), "1".to_owned(), "9".to_owned()),
        }),
        ..entry(Some("e1"))
    };
    let report = RedriveReport {
        entries: vec![omitted],
        skipped: 1,
        ..RedriveReport::default()
    };

    let shown = render(&report, false);

    assert!(shown.contains("attempts=- payload_omitted=70000 source=user.events.v1[1]@9\n"));
    assert!(shown.ends_with("\nredriven 0 message(s), skipped 1 without a value"));
}

#[test]
fn an_empty_report_is_only_the_summary() {
    assert_eq!(
        render(&RedriveReport::default(), true),
        "listed 0 message(s)"
    );
}

#[test]
fn an_invalid_configuration_is_status_2() {
    let mut invalid = args(true);
    invalid.worker.database.url = None;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&invalid, &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
}

#[test]
fn an_unreachable_broker_is_status_1_with_one_error_line() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(false), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(stdout, Vec::<u8>::new());
    let message = String::from_utf8(stderr).unwrap();
    assert!(message.starts_with("error: the redrive stopped after 0 message(s)"));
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
fn a_report_is_printed_and_a_closed_output_is_status_1() {
    let report = || RedriveReport {
        entries: vec![entry(Some("e1"))],
        republished: 1,
        never_committed: false,
        skipped: 0,
    };
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let printed = finish(Ok(report()), true, &mut stdout, &mut stderr);
    let closed = finish(Ok(report()), true, &mut Broken, &mut stderr);

    assert_eq!(printed, ExitCode::SUCCESS);
    assert!(
        String::from_utf8(stdout)
            .unwrap()
            .ends_with("listed 1 message(s)\n")
    );
    assert_eq!(closed, ExitCode::from(1));
    assert_eq!(String::from_utf8(stderr).unwrap(), "error: closed\n");
}

#[test]
fn a_dry_run_of_a_group_without_a_commit_explains_the_flag() {
    let report = RedriveReport {
        entries: vec![entry(Some("e1"))],
        republished: 0,
        never_committed: true,
        skipped: 0,
    };

    assert!(render(&report, true).ends_with("needs --from-oldest"));
    assert!(!render(&report, false).contains("--from-oldest"));
}
