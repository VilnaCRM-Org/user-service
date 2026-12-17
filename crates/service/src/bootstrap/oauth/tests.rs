use std::time::Duration;

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use user_infrastructure::jwt::UnavailableIssuer;

use super::*;
use crate::config::Config;

fn config() -> Config {
    use clap::Parser as _;

    let crate::cli::Command::Serve(mut args) =
        crate::cli::Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

fn token() -> AccessToken {
    AccessToken::new(
        TokenId::parse("abc123").unwrap(),
        std::time::SystemTime::UNIX_EPOCH,
        ClientId::parse("ClientCredId").unwrap(),
        None,
        vec![Scope::Email, Scope::Profile],
    )
}

struct Ports {
    issuer: Arc<dyn AccessTokenIssuer>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
}

fn ports() -> Ports {
    Ports {
        issuer: Arc::new(UnavailableIssuer),
        clock: Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH)),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
    }
}

#[test]
fn a_signer_that_cannot_sign_fails() {
    let signer = ServiceTokenSigner {
        issuer: Arc::new(UnavailableIssuer),
    };

    assert_eq!(
        signer.sign(&token(), Duration::from_hours(1)),
        Err(SigningFailed)
    );
}

#[test]
fn without_a_pool_there_is_no_token_endpoint() {
    let ports = ports();

    let state = state(None, &config(), &ports.issuer, &ports.clock, &ports.ids);

    assert!(state.token_endpoint.is_none());
}

#[tokio::test]
async fn with_a_pool_there_is_a_token_endpoint() {
    let ports = ports();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://app:unused@127.0.0.1:1/app")
        .unwrap();

    let state = state(
        Some(pool),
        &config(),
        &ports.issuer,
        &ports.clock,
        &ports.ids,
    );

    assert!(state.token_endpoint.is_some());
}
