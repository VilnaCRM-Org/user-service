use std::time::Duration;

use oauth_domain::client::ClientId;
use oauth_domain::scope::Scope;
use oauth_domain::token::TokenId;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::keys::{JWT_PRIVATE_PEM, JWT_PUBLIC_PEM, jwt_private_key_file};
use test_support::users::InMemoryUsers;
use user_infrastructure::jwt::UnavailableIssuer;

use super::*;
use crate::bootstrap::sign_in::SignInPorts;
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

fn user_token() -> AccessToken {
    AccessToken::new(
        TokenId::parse("abc123").unwrap(),
        std::time::SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(2))
            .unwrap(),
        ClientId::parse("ClientCredId").unwrap(),
        Some("owner@example.com".to_owned()),
        vec![Scope::Email],
    )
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
    users: Arc<dyn UserRepository>,
    sessions: Arc<dyn SessionStore>,
}

fn ports() -> Ports {
    let config = config();
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(std::time::SystemTime::UNIX_EPOCH));
    Ports {
        issuer: Arc::new(UnavailableIssuer),
        clock: Arc::clone(&clock),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        users: Arc::new(InMemoryUsers::new()),
        sessions: SignInPorts::unconnected(
            &config,
            Arc::new(test_support::kv::FakeKeyValueStore::new(clock)),
        )
        .unwrap()
        .sessions,
    }
}

fn dependencies<'a>(
    pool: Option<PgPool>,
    config: &'a Config,
    ports: &'a Ports,
) -> Dependencies<'a> {
    Dependencies {
        pool,
        config,
        issuer: &ports.issuer,
        clock: &ports.clock,
        ids: &ports.ids,
        users: &ports.users,
        sessions: &ports.sessions,
        consent: configured_consent(true),
    }
}

fn signer(user_key: Option<EncodingKey>) -> ServiceTokenSigner {
    ServiceTokenSigner {
        issuer: Arc::new(UnavailableIssuer),
        user_key,
    }
}

#[test]
fn a_signer_that_cannot_sign_fails() {
    assert_eq!(
        signer(None).sign(&token(), Duration::from_hours(1)),
        Err(SigningFailed)
    );
}

#[test]
fn a_user_token_needs_the_key_of_the_server() {
    assert_eq!(
        signer(None).sign(&user_token(), Duration::from_hours(1)),
        Err(SigningFailed)
    );
}

#[test]
fn a_user_token_is_shaped_like_the_one_of_the_league_bundle() {
    let key = EncodingKey::from_rsa_pem(JWT_PRIVATE_PEM).unwrap();

    let jwt = signer(Some(key))
        .sign(&user_token(), Duration::from_hours(1))
        .unwrap();

    let mut validation = jsonwebtoken::Validation::new(Algorithm::RS256);
    validation.set_audience(&["ClientCredId"]);
    validation.validate_exp = false;
    let decoded = jsonwebtoken::decode::<serde_json::Value>(
        &jwt,
        &jsonwebtoken::DecodingKey::from_rsa_pem(JWT_PUBLIC_PEM).unwrap(),
        &validation,
    )
    .unwrap();
    assert_eq!(
        decoded.claims,
        serde_json::json!({
            "aud": "ClientCredId",
            "jti": "abc123",
            "iat": 3600,
            "nbf": 3600,
            "exp": 7200,
            "sub": "owner@example.com",
            "scopes": ["email"],
        })
    );
}

#[test]
fn the_key_of_the_server_is_read_when_it_is_a_pem_rsa_key() {
    assert!(user_key(&jwt_private_key_file().display().to_string()).is_some());
    assert!(user_key("/nonexistent/private.pem").is_none());
    assert!(user_key(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).is_none());
}

#[test]
fn the_sealer_binds_the_text_text_to_its_purpose() {
    let sealer = CipherSealer {
        cipher: PayloadCipher::new("0123456789abcdef0123456789abcdef"),
    };

    let text = sealer
        .seal(Purpose::AuthorizationCode, "{\"a\":1}")
        .unwrap();

    assert_eq!(
        sealer.open(Purpose::AuthorizationCode, &text).unwrap(),
        "{\"a\":1}"
    );
    assert_eq!(sealer.open(Purpose::RefreshToken, &text), Err(OpenFailed));
    assert_eq!(
        sealer.open(Purpose::AuthorizationCode, "garbage"),
        Err(OpenFailed)
    );
}

#[test]
fn a_sealed_text_that_is_not_utf8_cannot_be_opened() {
    let cipher = PayloadCipher::new("0123456789abcdef0123456789abcdef");
    let text = cipher
        .seal(&[0xff, 0xfe], Purpose::RefreshToken.label().as_bytes())
        .unwrap();
    let vault = CipherSealer { cipher };

    assert_eq!(vault.open(Purpose::RefreshToken, &text), Err(OpenFailed));
}

#[tokio::test]
async fn without_a_pool_there_are_no_endpoints() {
    let ports = ports();
    let config = config();

    let state = state(&dependencies(None, &config, &ports));

    assert!(state.token_endpoint.is_none());
    assert!(state.authorize_endpoint.is_none());
}

#[tokio::test]
async fn with_a_pool_there_are_both_endpoints() {
    let ports = ports();
    let config = config();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://app:unused@127.0.0.1:1/app")
        .unwrap();

    let state = state(&dependencies(Some(pool), &config, &ports));

    assert!(state.token_endpoint.is_some());
    assert!(state.authorize_endpoint.is_some());
    assert!(state.resource_owners.is_some());
}

#[test]
fn the_consent_is_refused_unless_the_configuration_grants_it_implicitly() {
    assert_eq!(format!("{:?}", configured_consent(false)), "DeniedConsent");
    assert_eq!(format!("{:?}", configured_consent(true)), "ImplicitConsent");
}
