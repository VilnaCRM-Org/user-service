use std::process::ExitCode;

use rstest::rstest;

use super::{
    ACTOR_EMAIL, ACTOR_ID, PASSWORD, Refused, SeedSchemathesisArgs, TARGET_EMAIL, TARGET_ID,
    TWO_FACTOR_EMAIL, TWO_FACTOR_ID, TWO_FACTOR_SECRET, encrypted_secret,
    ensure_fixture_environment, fixture_users, report, run,
};
use user_domain::credential::SecretCipher as _;
use user_infrastructure::crypto::AesGcmSecretCipher;

/// The key of the Schemathesis stack: the letter a 32 times, in base64.
const KEY: &str = "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=";
use crate::cli::DatabaseArgs;

fn args(app_env: Option<&str>, url: Option<&str>) -> SeedSchemathesisArgs {
    SeedSchemathesisArgs {
        app_env: app_env.map(str::to_owned),
        two_factor_encryption_key: Some(KEY.to_owned()),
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
    let [actor, target, two_factor] = fixture_users("hash", "sealed").unwrap();

    assert_eq!(actor.id().to_string(), ACTOR_ID);
    assert_eq!(actor.email(), ACTOR_EMAIL);
    assert_eq!(target.id().to_string(), TARGET_ID);
    assert_eq!(target.email(), TARGET_EMAIL);
    assert_eq!(two_factor.id().to_string(), TWO_FACTOR_ID);
    assert_eq!(two_factor.email(), TWO_FACTOR_EMAIL);
    for user in [&actor, &target, &two_factor] {
        let record = user.record();
        assert!(record.confirmed);
        assert_eq!(record.password_hash, "hash");
        assert_eq!(record.has_password, Some(true));
        assert_eq!(record.last_accepted_totp_timestep, None);
    }
    for user in [&actor, &target] {
        assert!(!user.record().two_factor_enabled);
        assert_eq!(user.record().two_factor_secret, None);
    }
}

#[test]
fn the_two_factor_account_has_two_factor_enabled_with_the_sealed_secret() {
    let [_actor, _target, two_factor] = fixture_users("hash", "sealed").unwrap();

    assert!(two_factor.record().two_factor_enabled);
    assert_eq!(
        two_factor.record().two_factor_secret.as_deref(),
        Some("sealed")
    );
}

#[test]
fn the_secret_is_sealed_as_the_service_does_and_opens_with_the_same_key() {
    let sealed = encrypted_secret(Some(KEY)).unwrap();

    assert!(sealed.starts_with("v1:"));
    assert!(!sealed.contains(TWO_FACTOR_SECRET));
    let cipher = AesGcmSecretCipher::new("v1", KEY).unwrap();
    assert_eq!(cipher.decrypt(&sealed).unwrap(), TWO_FACTOR_SECRET);
}

#[test]
fn the_fixture_secret_is_base32_of_twenty_bytes() {
    assert_eq!(TWO_FACTOR_SECRET.len(), 32);
    assert!(
        TWO_FACTOR_SECRET
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || (b'2'..=b'7').contains(&byte))
    );
}

#[rstest]
#[case::missing(None, "TWO_FACTOR_ENCRYPTION_KEY is not set")]
#[case::unusable(Some("not a key"), "invalid")]
fn without_a_usable_key_the_secret_cannot_be_sealed(
    #[case] key: Option<&str>,
    #[case] message: &str,
) {
    let error = encrypted_secret(key).unwrap_err();

    assert!(
        error
            .to_string()
            .to_lowercase()
            .contains(&message.to_lowercase())
    );
}

#[test]
fn a_missing_key_fails_the_command_before_the_database_is_used() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut arguments = args(Some("test"), Some("postgres://app:pw@127.0.0.1:1/app"));
    arguments.two_factor_encryption_key = None;

    let status = run(&arguments, &mut stdout, &mut stderr);

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "error: TWO_FACTOR_ENCRYPTION_KEY is not set\n"
    );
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
        format!("seeded Schemathesis accounts {ACTOR_ID} {TARGET_ID} {TWO_FACTOR_ID}\n")
    );
    assert_eq!(closed, ExitCode::from(1));
    assert_eq!(failed, ExitCode::from(1));
}
