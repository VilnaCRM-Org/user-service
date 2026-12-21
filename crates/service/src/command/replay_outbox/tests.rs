use rstest::rstest;

use super::*;
use crate::cli::{DatabaseArgs, WorkerArgs};

fn args(from: &str, to: &str) -> ReplayArgs {
    ReplayArgs {
        worker: WorkerArgs {
            app_env: Some("test".to_owned()),
            database: DatabaseArgs {
                url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
                acquire_timeout: Some("100ms".to_owned()),
                ..DatabaseArgs::default()
            },
            ..WorkerArgs::default()
        },
        from: from.to_owned(),
        to: to.to_owned(),
    }
}

#[test]
fn a_range_of_two_instants_is_read_in_order() {
    let (from, to) = range(&args("2026-11-14T10:00:00Z", "2026-11-14T11:00:00+01:00")).unwrap();

    assert_eq!(to.duration_since(from).unwrap(), std::time::Duration::ZERO);
}

#[rstest]
#[case("yesterday", "2026-11-14T10:00:00Z", RangeError::From)]
#[case("2026-11-14T10:00:00Z", "tomorrow", RangeError::To)]
#[case("2026-11-15T10:00:00Z", "2026-11-14T10:00:00Z", RangeError::Order)]
fn a_range_that_is_not_usable_names_the_option(
    #[case] from: &str,
    #[case] to: &str,
    #[case] expected: RangeError,
) {
    assert_eq!(range(&args(from, to)).unwrap_err(), expected);
}

#[test]
fn the_messages_name_the_option() {
    assert!(RangeError::From.to_string().starts_with("--from"));
    assert!(RangeError::To.to_string().starts_with("--to"));
    assert!(RangeError::Order.to_string().contains("not be after"));
}

#[test]
fn an_unusable_range_is_status_2_with_one_error_line() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args("x", "y"), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout, Vec::<u8>::new());
    assert!(
        String::from_utf8(stderr)
            .unwrap()
            .starts_with("error: --from")
    );
}

#[test]
fn an_invalid_configuration_is_status_2() {
    let mut invalid = args("2026-11-14T10:00:00Z", "2026-11-14T11:00:00Z");
    invalid.worker.database.url = None;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&invalid, &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
}

#[test]
fn a_replay_against_an_unreachable_database_is_status_1() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(
        &args("2026-11-14T10:00:00Z", "2026-11-14T11:00:00Z"),
        &mut stdout,
        &mut stderr,
    );

    assert_eq!(status, ExitCode::from(1));
    assert!(String::from_utf8(stderr).unwrap().starts_with("error: "));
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
fn a_count_is_printed_and_a_closed_output_is_status_1() {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let printed = finish(Ok(3), &mut stdout, &mut stderr);
    let closed = finish(Ok(3), &mut Broken, &mut stderr);

    assert_eq!(printed, ExitCode::SUCCESS);
    assert_eq!(
        String::from_utf8(stdout).unwrap(),
        "replayed 3 message(s)\n"
    );
    assert_eq!(closed, ExitCode::from(1));
    assert_eq!(String::from_utf8(stderr).unwrap(), "error: closed\n");
}
