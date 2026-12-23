use test_support::keys::{jwt_private_key_file, jwt_public_key_file};

use super::*;
use crate::cli::ServeArgs;

fn config(change: impl FnOnce(&mut ServeArgs)) -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.auth.jwt_private_key_file = Some(jwt_private_key_file().display().to_string());
    args.auth.jwt_public_key_file = Some(jwt_public_key_file().display().to_string());
    args.auth.oauth_private_key_file = Some(jwt_private_key_file().display().to_string());
    args.auth.oauth_encryption_key = Some("oauth-key".to_owned());
    args.auth.two_factor_encryption_key = Some("two-factor-key".to_owned());
    change(&mut args);
    Config::from_args(args).unwrap()
}

#[test]
fn every_key_that_is_there_has_a_fingerprint_of_its_own() {
    let found = keys(&config(|_| {}).auth);

    let names: Vec<_> = found.iter().map(|key| key.name).collect();
    assert_eq!(
        names,
        ["jwt", "oauth", "oauth-encryption", "two-factor-encryption"]
    );
    assert!(found.iter().all(|key| key.fingerprint.len() == 64));
    assert!(found.iter().all(|key| !key.accepted));
}

#[test]
fn a_missing_file_and_an_empty_secret_have_no_fingerprint() {
    let config = config(|args| {
        args.auth.jwt_public_key_file = Some("/nonexistent/public.pem".to_owned());
        args.auth.oauth_encryption_key = Some(String::new());
    });

    let names: Vec<_> = keys(&config.auth).iter().map(|key| key.name).collect();

    assert_eq!(names, ["oauth", "two-factor-encryption"]);
}

#[test]
fn only_the_named_keys_may_change() {
    let config = config(|args| {
        args.auth.accepted_key_changes = Some("jwt, oauth-encryption".to_owned());
    });

    let accepted: Vec<_> = keys(&config.auth)
        .iter()
        .filter(|key| key.accepted)
        .map(|key| key.name)
        .collect();

    assert_eq!(accepted, ["jwt", "oauth-encryption"]);
}

#[test]
fn a_fingerprint_depends_on_the_name_and_the_bytes() {
    let one = separated("jwt", b"key");

    assert_ne!(one, separated("oauth", b"key"));
    assert_ne!(one, separated("jwt", b"other"));
}

#[test]
fn white_space_around_a_secret_changes_it_and_around_a_key_file_does_not() {
    let padded_file = std::env::temp_dir().join(format!("padded-key-{}.pem", std::process::id()));
    let text = std::fs::read_to_string(jwt_public_key_file()).unwrap();
    std::fs::write(&padded_file, format!("\n{text}\n\n")).unwrap();
    let before = keys(&config(|_| {}).auth);

    let after = keys(
        &config(|args| {
            args.auth.jwt_public_key_file = Some(padded_file.display().to_string());
            args.auth.oauth_encryption_key = Some("oauth-key\n".to_owned());
        })
        .auth,
    );
    std::fs::remove_file(&padded_file).unwrap();

    let changed: Vec<_> = before
        .iter()
        .zip(&after)
        .filter(|(old, new)| old.fingerprint != new.fingerprint)
        .map(|(old, _)| old.name)
        .collect();
    assert_eq!(changed, ["oauth-encryption"]);
}

#[test]
fn the_error_names_the_key_and_the_setting_that_accepts_it() {
    let text = KeyChanged("jwt").to_string();

    assert!(text.contains("`jwt`"));
    assert!(text.contains("ACCEPTED_KEY_CHANGES=jwt"));
}
