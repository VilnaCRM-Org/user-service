//! The worker commands refuse an empty environment before they touch a database or a broker.

use rstest::rstest;

use crate::support::Scratch;

#[rstest]
#[case(&["outbox-relay"])]
#[case(&["consume"])]
#[case(&["mail-relay"])]
#[case(&["reap"])]
#[case(&["redrive", "--topic", "user.events.v1", "--limit", "1"])]
#[case(&["replay-outbox", "--from", "2026-11-14T10:00:00Z", "--to", "2026-11-14T11:00:00Z"])]
fn a_worker_command_without_configuration_exits_with_status_2(#[case] arguments: &[&str]) {
    let scratch = Scratch::new();

    let output = scratch.run(arguments, &[]);

    assert_eq!(output.status.code(), Some(2));
}
