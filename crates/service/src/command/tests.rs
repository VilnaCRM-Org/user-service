use super::*;
use crate::cli::{MailRelayArgs, ReapArgs, RedriveArgs, ReplayArgs, WorkerArgs};

fn status(command: Command) -> ExitCode {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    run(command, &mut stdout, &mut stderr)
}

#[test]
fn every_worker_command_is_dispatched_and_rejects_an_empty_configuration() {
    let rejected = ExitCode::from(REJECTED);
    let redrive = RedriveArgs {
        worker: WorkerArgs::default(),
        topic: "user.events.v1".to_owned(),
        limit: 1,
        from_oldest: false,
        dry_run: true,
    };
    let replay = ReplayArgs {
        worker: WorkerArgs::default(),
        from: "2026-11-14T10:00:00Z".to_owned(),
        to: "2026-11-14T11:00:00Z".to_owned(),
    };

    assert_eq!(
        status(Command::OutboxRelay(WorkerArgs::default())),
        rejected
    );
    assert_eq!(status(Command::Consume(WorkerArgs::default())), rejected);
    assert_eq!(
        status(Command::MailRelay(MailRelayArgs::default())),
        rejected
    );
    assert_eq!(status(Command::Redrive(redrive)), rejected);
    assert_eq!(status(Command::ReplayOutbox(replay)), rejected);
    assert_eq!(
        status(Command::Reap(ReapArgs {
            worker: WorkerArgs::default(),
            before: None,
        })),
        rejected
    );
}

#[test]
fn routes_export_writes_the_route_file_of_the_router_to_standard_output() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let code = run(
        Command::RoutesExport(crate::cli::ExportArgs { output: None }),
        &mut stdout,
        &mut stderr,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(String::from_utf8(stdout).unwrap(), routes_export::json());
    assert_eq!(stderr, Vec::<u8>::new());
}
