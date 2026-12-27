use std::process::ExitCode;

use oauth_domain::client::ClientId;
use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use rstest::rstest;

use super::{MIN_SECRET_LENGTH, Refused, RegisterOauthClientArgs, finish, requested, run};
use crate::cli::DatabaseArgs;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

fn args() -> RegisterOauthClientArgs {
    RegisterOauthClientArgs {
        app_env: Some("test".to_owned()),
        client_id: Some("smoke-1".to_owned()),
        client_secret: Some(SECRET.to_owned()),
        name: "Smoke test".to_owned(),
        scopes: vec!["email".to_owned()],
        database: DatabaseArgs {
            url: Some("postgres://app:pw@127.0.0.1:1/app".to_owned()),
            acquire_timeout: Some("100ms".to_owned()),
            ..DatabaseArgs::default()
        },
    }
}

fn outcome(args: &RegisterOauthClientArgs) -> (ExitCode, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let status = run(args, &mut stdout, &mut stderr);
    (
        status,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn the_client_asks_tokens_for_itself_only() {
    let hasher = Sha256ClientSecrets::new();

    let client = requested(&args(), &hasher).unwrap();

    assert_eq!(client.id.as_str(), "smoke-1");
    assert_eq!(client.name, "Smoke test");
    assert_eq!(client.grants, vec![Grant::ClientCredentials]);
    assert_eq!(client.scopes, vec![Scope::Email]);
    assert_eq!(client.redirect_uris, Vec::new());
    assert!(client.active);
    assert!(!client.allow_plain_text_pkce);
    let stored = client.secret.unwrap();
    assert_ne!(stored.as_str(), SECRET);
    assert!(hasher.matches(SECRET, &stored));
}

#[rstest]
#[case::no_identifier(|args: &mut RegisterOauthClientArgs| args.client_id = None, Refused::Identifier)]
#[case::malformed_identifier(|args: &mut RegisterOauthClientArgs| args.client_id = Some("a b".to_owned()), Refused::Identifier)]
#[case::no_secret(|args: &mut RegisterOauthClientArgs| args.client_secret = None, Refused::Secret)]
#[case::short_secret(|args: &mut RegisterOauthClientArgs| args.client_secret = Some("a".repeat(MIN_SECRET_LENGTH - 1)), Refused::Secret)]
#[case::blank_name(|args: &mut RegisterOauthClientArgs| args.name = " ".to_owned(), Refused::Name)]
#[case::unknown_scope(|args: &mut RegisterOauthClientArgs| args.scopes.push("admin".to_owned()), Refused::Scopes)]
#[case::empty_scope(|args: &mut RegisterOauthClientArgs| args.scopes = vec![String::new()], Refused::Scopes)]
fn an_unusable_argument_is_refused_before_the_database_is_asked(
    #[case] change: fn(&mut RegisterOauthClientArgs),
    #[case] refused: Refused,
) {
    let mut changed = args();
    change(&mut changed);

    let (status, stdout, stderr) = outcome(&changed);

    assert_eq!(status, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert_eq!(stderr, format!("error: {refused}\n"));
}

#[test]
fn production_refuses_an_unencrypted_connection() {
    let mut changed = args();
    changed.app_env = Some("prod".to_owned());
    changed.database.url = Some("postgres://app:pw@db.example:5432/app?sslmode=disable".to_owned());

    assert_eq!(outcome(&changed).0, ExitCode::from(2));
}

#[test]
fn an_unknown_environment_is_refused() {
    let mut changed = args();
    changed.app_env = Some("somewhere".to_owned());

    assert_eq!(outcome(&changed).0, ExitCode::from(2));
}

#[test]
fn an_unreachable_database_fails_the_command() {
    let (status, stdout, stderr) = outcome(&args());

    assert_eq!(status, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error: "));
    assert!(!stderr.contains(SECRET));
}

#[test]
fn the_debug_form_holds_no_secret() {
    let text = format!("{:?}", args());

    assert!(text.contains("smoke-1"));
    assert!(!text.contains(SECRET));
    assert!(!text.contains("app:pw"));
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
fn a_closed_output_is_status_1() {
    let id = ClientId::parse("smoke-1").unwrap();

    let status = finish(Ok(id), &mut Broken, &mut Vec::new());

    assert_eq!(status, ExitCode::from(1));
}
