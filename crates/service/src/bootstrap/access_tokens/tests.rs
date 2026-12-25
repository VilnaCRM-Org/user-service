use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{Clock, UuidGenerator};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::keys::{jwt_private_key_file, jwt_public_key_file};
use user_domain::access_token::{AccessTokenRejection, IssueFailed};

use super::access_tokens;
use crate::cli::ServeArgs;
use crate::config::Config;

fn config(private: &str, public: &str) -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.auth.jwt_private_key_file = Some(private.to_owned());
    args.auth.jwt_public_key_file = Some(public.to_owned());
    Config::from_args(args).unwrap()
}

fn ports() -> (Arc<dyn Clock>, Arc<dyn UuidGenerator>) {
    (
        Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_hours(500_000))
                .unwrap(),
        )),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    )
}

#[test]
fn readable_keys_give_a_working_issuer_and_verifier() {
    let (clock, ids) = ports();
    let config = config(
        jwt_private_key_file().to_str().unwrap(),
        jwt_public_key_file().to_str().unwrap(),
    );

    let (issuer, verifier) = access_tokens(&config, &clock, &ids);

    let token = issuer.issue("user-1", "session-1").unwrap();
    let principal = verifier.verify(&token).unwrap();
    assert_eq!(principal.subject(), "user-1");
    assert_eq!(principal.session_id(), Some("session-1"));
}

#[test]
fn two_instances_with_the_same_sealed_keys_accept_the_tokens_of_each_other() {
    let (clock, ids) = ports();
    let config = config(
        jwt_private_key_file().to_str().unwrap(),
        jwt_public_key_file().to_str().unwrap(),
    );
    let (first_issuer, first_verifier) = access_tokens(&config, &clock, &ids);
    let (second_issuer, second_verifier) = access_tokens(&config, &clock, &ids);

    let of_first = first_issuer.issue("user-1", "session-1").unwrap();
    let of_second = second_issuer.issue("user-2", "session-2").unwrap();

    assert_eq!(
        second_verifier.verify(&of_first).unwrap().subject(),
        "user-1"
    );
    assert_eq!(
        first_verifier.verify(&of_second).unwrap().subject(),
        "user-2"
    );
}

#[test]
fn missing_key_files_give_an_issuer_and_a_verifier_that_refuse_everything() {
    let (clock, ids) = ports();
    let config = config("/nonexistent/private.pem", "/nonexistent/public.pem");

    let (issuer, verifier) = access_tokens(&config, &clock, &ids);

    assert_eq!(issuer.issue("user-1", "session-1"), Err(IssueFailed));
    assert_eq!(verifier.verify("a.b.c"), Err(AccessTokenRejection::Invalid));
}

#[test]
fn files_that_are_no_keys_give_an_issuer_and_a_verifier_that_refuse_everything() {
    let (clock, ids) = ports();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let config = config(path, path);

    let (issuer, verifier) = access_tokens(&config, &clock, &ids);

    assert_eq!(issuer.issue("user-1", "session-1"), Err(IssueFailed));
    assert_eq!(verifier.verify("a.b.c"), Err(AccessTokenRejection::Invalid));
}
