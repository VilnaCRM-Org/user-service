use std::process::ExitCode;

use clap::Parser as _;
use rstest::rstest;

use super::{NotWired, run};
use crate::cli::Cli;
use crate::command;

#[test]
fn the_error_names_the_subcommand() {
    assert_eq!(
        NotWired { command: "consume" }.to_string(),
        "`service consume` is not wired yet"
    );
}

#[test]
fn it_writes_one_error_line_and_fails() {
    let mut stderr = Vec::new();

    let status = run("reap", &mut stderr);

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "error: `service reap` is not wired yet\n"
    );
}

#[rstest]
#[case::outbox_relay(&["outbox-relay"], "outbox-relay")]
#[case::mail_relay(&["mail-relay"], "mail-relay")]
#[case::consume(&["consume"], "consume")]
#[case::reap(&["reap"], "reap")]
#[case::reap_before(&["reap", "--before", "2027-01-01T00:00:00Z"], "reap")]
#[case::redrive(&["redrive", "--topic", "user.events.v1", "--limit", "5", "--dry-run"], "redrive")]
#[case::replay_outbox(&["replay-outbox", "--from", "2027-01-01T00:00:00Z", "--to", "2027-01-02T00:00:00Z"], "replay-outbox")]
fn every_unimplemented_subcommand_exits_with_a_clear_error(
    #[case] arguments: &[&str],
    #[case] name: &str,
) {
    let cli =
        Cli::try_parse_from(std::iter::once("service").chain(arguments.iter().copied())).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = command::run(cli.command, &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(stdout.len(), 0);
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        format!("error: `service {name}` is not wired yet\n")
    );
}
