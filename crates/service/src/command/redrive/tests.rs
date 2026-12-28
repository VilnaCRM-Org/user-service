use std::process::ExitCode;

use super::*;

fn entry() -> RedriveEntry {
    RedriveEntry {
        topic: "t.dlq".to_owned(),
        position: (1, 7),
        event_id: Some("id".to_owned()),
        event_type: None,
        error_class: Some("permanent".to_owned()),
        attempts: Some("3".to_owned()),
    }
}

fn report(never_committed: bool) -> RedriveReport {
    RedriveReport {
        entries: vec![entry()],
        republished: 1,
        never_committed,
    }
}

#[test]
fn a_dead_letter_is_one_line_with_a_dash_for_what_is_missing() {
    let text = render(&report(false), false);

    assert_eq!(
        text,
        "t.dlq[1]@7 event_id=id type=- class=permanent attempts=3\nredriven 1 message(s)"
    );
}

#[test]
fn a_dry_run_lists_and_warns_about_a_first_redrive() {
    let text = render(&report(true), true);

    assert!(text.contains("listed 1 message(s)"), "{text}");
    assert!(text.contains("--from-oldest"), "{text}");
}

#[test]
fn the_redrive_reads_with_a_group_of_its_own() {
    assert_eq!(group("service"), "service.redrive");
}

#[test]
fn a_report_goes_to_standard_output() {
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = finish(Ok(report(false)), false, &mut out, &mut err);

    assert_eq!(code, ExitCode::SUCCESS);
    assert!(String::from_utf8(out).unwrap().ends_with("message(s)\n"));
    assert_eq!(String::from_utf8_lossy(&err), "");
}

#[test]
fn a_failure_goes_to_standard_error() {
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = finish(Err("boom".into()), false, &mut out, &mut err);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(String::from_utf8(err).unwrap(), "error: boom\n");
    assert_eq!(String::from_utf8_lossy(&out), "");
}

#[test]
fn a_report_that_cannot_be_written_fails() {
    let (mut out, mut err): (&mut [u8], _) = (&mut [], Vec::new());

    let code = finish(Ok(report(false)), false, &mut out, &mut err);

    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn only_a_dry_run_of_a_first_redrive_warns() {
    for (never_committed, dry_run) in [(false, true), (true, false)] {
        let text = render(&report(never_committed), dry_run);

        assert!(!text.contains("--from-oldest"), "{text}");
    }
}
