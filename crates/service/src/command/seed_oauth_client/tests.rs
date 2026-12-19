use std::process::ExitCode;

use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use rstest::rstest;

use super::{
    CLIENT_ID, CLIENT_SECRET, Refused, SeedOauthClientArgs, ensure_fixture_environment,
    fixture_client, report, run,
};
use crate::cli::DatabaseArgs;

fn args(app_env: Option<&str>, url: Option<&str>) -> SeedOauthClientArgs {
    SeedOauthClientArgs {
        app_env: app_env.map(str::to_owned),
        database: DatabaseArgs {
            url: url.map(str::to_owned),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
    }
}

#[rstest]
#[case("test")]
#[case("schemathesis")]
#[case("load")]
fn the_fixture_environments_are_accepted(#[case] name: &str) {
    assert_eq!(ensure_fixture_environment(Some(name)), Ok(()));
}

#[rstest]
#[case::prod(Some("prod"), "prod")]
#[case::dev(Some("dev"), "dev")]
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
            "`service seed-oauth-client` runs only with APP_ENV set to test, schemathesis or load (APP_ENV is {found})"
        )
    );
}

#[test]
fn the_fixture_client_is_the_php_client_without_the_password_grant() {
    let hasher = Sha256ClientSecrets::new();

    let client = fixture_client(&hasher).unwrap();

    assert_eq!(client.id.as_str(), CLIENT_ID);
    assert_eq!(client.name, "Schemathesis Client");
    assert_eq!(
        client.grants,
        vec![Grant::AuthorizationCode, Grant::RefreshToken]
    );
    assert_eq!(client.scopes, vec![Scope::Email, Scope::Profile]);
    assert!(client.has_redirect_uri("https://example.com"));
    assert!(client.active);
    assert!(!client.allow_plain_text_pkce);
}

#[test]
fn the_secret_of_the_fixture_client_is_stored_hashed() {
    let hasher = Sha256ClientSecrets::new();

    let stored = fixture_client(&hasher).unwrap().secret.unwrap();

    assert_ne!(stored.as_str(), CLIENT_SECRET);
    assert!(hasher.matches(CLIENT_SECRET, &stored));
}

#[test]
fn outside_a_fixture_environment_it_refuses_before_reading_the_database() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let status = run(&args(Some("prod"), None), &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout.len(), 0);
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "error: `service seed-oauth-client` runs only with APP_ENV set to test, schemathesis or load (APP_ENV is prod)\n"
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

    let cli = crate::cli::Cli::try_parse_from(["service", "seed-oauth-client"]).unwrap();

    assert_eq!(cli.command.name(), "seed-oauth-client");
    let crate::cli::Command::SeedOauthClient(args) = cli.command else {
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
fn the_seeded_client_is_printed_and_a_closed_output_is_status_1() {
    let id = || oauth_domain::client::ClientId::parse(CLIENT_ID).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());

    let printed = report(Ok(id()), &mut stdout, &mut stderr);
    let closed = report(Ok(id()), &mut Broken, &mut stderr);
    let failed = report(Err("boom".into()), &mut stdout, &mut stderr);

    assert_eq!(printed, ExitCode::SUCCESS);
    assert!(
        String::from_utf8(stdout)
            .unwrap()
            .starts_with("seeded OAuth client ")
    );
    assert_eq!(closed, ExitCode::from(1));
    assert_eq!(failed, ExitCode::from(1));
}
