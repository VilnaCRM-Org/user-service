use std::sync::Arc;
use std::time::SystemTime;

use test_support::clock::FakeClock;
use test_support::kv::FakeKeyValueStore;
use user_domain::credential::CipherError;

use super::TwoFactorPorts;
use crate::bootstrap::BootstrapError;
use crate::cli::ServeArgs;
use crate::config::read::Secret;
use crate::config::{AppEnv, Config};

const KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

fn config(key: &str) -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    let mut config = Config::from_args(args).unwrap();
    config.auth.two_factor_encryption_key = Secret::new(key);
    config
}

fn ports(config: &Config) -> Result<TwoFactorPorts, BootstrapError> {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    TwoFactorPorts::unconnected(config, Arc::new(FakeKeyValueStore::new(clock)))
}

#[tokio::test]
async fn a_key_of_32_bytes_gives_a_cipher_that_round_trips() {
    let ports = ports(&config(KEY)).unwrap();

    let sealed = ports.cipher.encrypt("SECRET").unwrap();

    assert!(sealed.starts_with("v1:"));
    assert_eq!(ports.cipher.decrypt(&sealed).unwrap(), "SECRET");
}

#[tokio::test]
async fn an_unusable_key_outside_production_leaves_a_cipher_that_fails() {
    let ports = ports(&config("")).unwrap();

    assert_eq!(ports.cipher.encrypt("SECRET"), Err(CipherError::InvalidKey));
    assert_eq!(ports.cipher.decrypt("v1:x"), Err(CipherError::InvalidKey));
}

#[tokio::test]
async fn an_unusable_key_stops_a_production_service() {
    let mut config = config("not-a-key");
    config.app_env = AppEnv::Prod;

    let error = ports(&config).unwrap_err();

    assert!(matches!(
        error,
        BootstrapError::TwoFactorKey(CipherError::InvalidKey)
    ));
    assert_eq!(
        error.to_string(),
        "TWO_FACTOR_ENCRYPTION_KEY is not a base64 key of 32 bytes"
    );
}

#[tokio::test]
async fn a_database_url_that_cannot_be_parsed_is_a_database_error() {
    let mut config = config(KEY);
    config.database.url = "not a url".to_owned();

    assert!(matches!(ports(&config), Err(BootstrapError::Database(_))));
}
