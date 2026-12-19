use std::process::ExitCode;

use rstest::rstest;

use super::{
    ACTOR_EMAIL, ACTOR_ID, PASSWORD, Refused, SeedSchemathesisArgs, TARGET_EMAIL, TARGET_ID,
    ensure_fixture_environment, fixture_users, report, run,
};
use crate::cli::DatabaseArgs;

fn args(app_env: Option<&str>, url: Option<&str>) -> SeedSchemathesisArgs {
    SeedSchemathesisArgs {
        app_env: app_env.map(str::to_owned),
        database: DatabaseArgs {
            url: url.map(str::to_owned),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
    }
}

#[rstest]
#[case("schemathesis")]
#[case("test")]
fn the_fixture_environments_are_accepted(#[case] name: &str) {
    assert_eq!(ensure_fixture_environment(Some(name)), Ok(()));
}

#[rstest]
#[case::prod(Some("prod"), "prod")]
#[case::dev(Some("dev"), "dev")]
#[case::load(Some("load"), "load")]
#[case::empty(Some(""), "")]
#[case::upper_case(Some("TEST"), "TEST")]
#[case::unset(None, "unset")]
fn every_other_environment_is_refused(#[case] name: Option<&str>, #[case] found: &str) {
    let refused = ensure_fixture_environment(name).unwrap_err();

    assert_eq!(
        refused,
        Refused {
            found: found.to_owned()
        }
    );
    assert_eq!(
        refused.to_string(),
        format!(
            "`service seed-schemathesis` runs only with APP_ENV set to schemathesis or test (APP_ENV is {found})"
        )
    );
}

#[test]
fn the_fixture_accounts_are_confirmed_and_have_well_known_identities() {
    let [actor, target] = fixture_users("hash").unwrap();

    assert_eq!(actor.id().to_string(), ACTOR_ID);
    assert_eq!(actor.email(), ACTOR_EMAIL);
    assert_eq!(target.id().to_string(), TARGET_ID);
    assert_eq!(target.email(), TARGET_EMAIL);
    for user in [&actor, &target] {
        let record = user.record();
        assert!(record.confirmed);
        assert!(!record.two_factor_enabled);
        assert_eq!(record.password_hash, "hash");
        assert_eq!(record.has_password, Some(true));
    }
}

#[test]
fn the_fixture_password_satisfies_the_password_policy() {
    assert!(user_domain::user::Password::parse(PASSWORD).is_ok());
}

#[test]
fn outside_a_fixture_environment_it_refuses_before_reading_the_database() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(Some("prod"), None), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout.len(), 0);
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "error: `service seed-schemathesis` runs only with APP_ENV set to schemathesis or test (APP_ENV is prod)\n"
    );
}

#[test]
fn without_a_database_url_the_configuration_is_rejected() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(Some("test"), None), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout.len(), 0);
}

#[test]
fn an_unreachable_database_fails_the_command() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(
        &args(Some("test"), Some("postgres://app:pw@127.0.0.1:1/app")),
        &mut stdout,
        &mut stderr,
    );

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(stdout.len(), 0);
    assert!(String::from_utf8(stderr).unwrap().starts_with("error: "));
}

#[cfg(feature = "test-fixtures")]
#[test]
fn the_command_line_names_the_command_and_binds_the_variables() {
    use clap::Parser as _;

    let cli = crate::cli::Cli::try_parse_from(["service", "seed-schemathesis"]).unwrap();

    assert_eq!(cli.command.name(), "seed-schemathesis");
    let crate::cli::Command::SeedSchemathesis(args) = cli.command else {
        panic!("not the seed command");
    };
    #[expect(
        clippy::disallowed_methods,
        reason = "the variable is bound by clap, so the test compares with what the environment holds"
    )]
    let environment = std::env::var("APP_ENV").ok();
    assert_eq!(args.app_env, environment);
}

struct Broken;

impl std::io::Write for Broken {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_seeded_accounts_are_printed_and_a_closed_output_is_status_1() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let printed = report(Ok(()), &mut stdout, &mut stderr);
    let closed = report(Ok(()), &mut Broken, &mut stderr);
    let failed = report(Err("boom".into()), &mut stdout, &mut stderr);

    assert_eq!(printed, ExitCode::SUCCESS);
    assert_eq!(
        String::from_utf8(stdout).unwrap(),
        format!("seeded Schemathesis accounts {ACTOR_ID} {TARGET_ID}\n")
    );
    assert_eq!(closed, ExitCode::from(1));
    assert_eq!(failed, ExitCode::from(1));
}
